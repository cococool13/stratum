use std::fs;
use std::path::Path;

use chrono::Utc;
use stratum_types::*;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum LedgerError {
    #[error("failed reading ledger: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed parsing ledger json: {0}")]
    Json(#[from] serde_json::Error),
}

pub fn load_or_create(path: &Path, hostname: &str) -> Result<LedgerJournal, LedgerError> {
    if path.exists() {
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    } else {
        let now = Utc::now();
        Ok(LedgerJournal {
            schema_version: 1,
            machine_hostname: hostname.to_string(),
            created_at: now,
            updated_at: now,
            entries: Vec::new(),
        })
    }
}

pub fn save_atomic(path: &Path, journal: &LedgerJournal) -> Result<(), LedgerError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(journal)?;
    fs::write(&tmp, body)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn record_entry(
    journal: &mut LedgerJournal,
    rule_id: &str,
    tier: RiskTier,
    action: ActionSpec,
    before: CapturedBeforeState,
    applied_ok: bool,
) -> String {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now();
    journal.entries.push(TransactionEntry {
        entry_id: id.clone(),
        rule_id: rule_id.to_string(),
        tier,
        applied_at: now,
        action,
        before,
        applied_ok,
        rolled_back_at: None,
    });
    journal.updated_at = now;
    id
}

pub fn active_rollback_order(journal: &LedgerJournal) -> Vec<&TransactionEntry> {
    journal
        .entries
        .iter()
        .rev()
        .filter(|e| e.applied_ok && e.rolled_back_at.is_none())
        .collect()
}

pub fn mark_rolled_back(journal: &mut LedgerJournal, entry_id: &str) -> bool {
    let now = Utc::now();
    for entry in &mut journal.entries {
        if entry.entry_id == entry_id && entry.rolled_back_at.is_none() {
            entry.rolled_back_at = Some(now);
            journal.updated_at = now;
            return true;
        }
    }
    false
}

/// Emits a zero-resident Windows Scheduled Task XML that fires ONLY once after
/// Windows Update installs packages (WindowsUpdateClient EventID 19) to diff & reconcile drift.
pub fn generate_post_update_drift_task_xml(stratum_cli_path: &str, auto_reconcile: bool) -> String {
    let args = if auto_reconcile {
        "drift --reconcile --quiet"
    } else {
        "drift --notify-only"
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>Stratum</Author>
    <Description>Zero-resident post-Windows-Update declarative drift reconciliation.</Description>
  </RegistrationInfo>
  <Triggers>
    <EventTrigger>
      <Enabled>true</Enabled>
      <Subscription>&lt;QueryList&gt;&lt;Query Id="0" Path="Microsoft-Windows-WindowsUpdateClient/Operational"&gt;&lt;Select Path="Microsoft-Windows-WindowsUpdateClient/Operational"&gt;*[System[(EventID=19)]]&lt;/Select&gt;&lt;/Query&gt;&lt;/QueryList&gt;</Subscription>
      <Delay>PT2M</Delay>
    </EventTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>S-1-5-18</UserId>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>
    <Enabled>true</Enabled>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{stratum_cli_path}</Command>
      <Arguments>{args}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn ledger_records_persists_and_reverses_rollback_order() {
        let dir = std::env::temp_dir().join(format!("stratum-ledger-test-{}", Uuid::new_v4()));
        let path = dir.join("ledger.json");
        let mut journal = load_or_create(&path, "TEST-PC").expect("create journal");
        let id1 = record_entry(
            &mut journal,
            "rule.first",
            RiskTier::Tier1ProvenSafe,
            ActionSpec::BcdEdit {
                identifier: "{current}".into(),
                element: "useplatformclock".into(),
                value: None,
            },
            CapturedBeforeState::BcdValue {
                value: Some("Yes".into()),
            },
            true,
        );
        let id2 = record_entry(
            &mut journal,
            "rule.second",
            RiskTier::Tier1ProvenSafe,
            ActionSpec::ServiceStart {
                service_name: "DiagTrack".into(),
                start_mode: ServiceStartMode::Disabled,
            },
            CapturedBeforeState::ServiceMode {
                mode: ServiceStartMode::Automatic,
            },
            true,
        );
        save_atomic(&path, &journal).expect("save atomic");

        let mut loaded = load_or_create(&path, "TEST-PC").expect("reload journal");
        let order: Vec<&str> = active_rollback_order(&loaded)
            .iter()
            .map(|e| e.entry_id.as_str())
            .collect();
        assert_eq!(order, vec![id2.as_str(), id1.as_str()]);

        assert!(mark_rolled_back(&mut loaded, &id2));
        assert_eq!(active_rollback_order(&loaded).len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drift_task_xml_uses_windows_update_event_trigger() {
        let xml = generate_post_update_drift_task_xml(r"C:\Program Files\Stratum\stratum.exe", true);
        assert!(xml.contains("EventID=19"));
        assert!(xml.contains("drift --reconcile --quiet"));
    }
}
