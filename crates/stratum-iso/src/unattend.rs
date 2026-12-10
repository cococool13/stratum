use stratum_types::*;

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Generates a deterministic, servicing-safe `autounattend.xml` for official Microsoft
/// Windows 11 Pro/Home or Windows 11 IoT Enterprise LTSC 2024 ISOs.
pub fn generate_autounattend_xml(recipe: &IsoRecipe) -> String {
    let user = xml_escape(&recipe.offline_local_account_name);
    let bypass_cmds = if recipe.bypass_tpm_ram_requirements {
        r#"        <RunSynchronousCommand wcm:action="add">
          <Order>1</Order>
          <Path>reg.exe add "HKLM\SYSTEM\Setup\LabConfig" /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>2</Order>
          <Path>reg.exe add "HKLM\SYSTEM\Setup\LabConfig" /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>
        <RunSynchronousCommand wcm:action="add">
          <Order>3</Order>
          <Path>reg.exe add "HKLM\SYSTEM\Setup\LabConfig" /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path>
        </RunSynchronousCommand>"#
    } else {
        ""
    };

    let mut specialize_cmds = vec![
        r#"reg.exe add "HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE" /v BypassNRO /t REG_DWORD /d 1 /f"#.to_string(),
        r#"reg.exe add "HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent" /v DisableWindowsConsumerFeatures /t REG_DWORD /d 1 /f"#.to_string(),
    ];

    if recipe.remove_ai_copilot_recall {
        specialize_cmds.push(
            r#"reg.exe add "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot" /v TurnOffWindowsCopilot /t REG_DWORD /d 1 /f"#.into(),
        );
        specialize_cmds.push(
            r#"reg.exe add "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI" /v DisableAIDataAnalysis /t REG_DWORD /d 1 /f"#.into(),
        );
        specialize_cmds.push(
            r#"reg.exe add "HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI" /v AllowRecallEnablement /t REG_DWORD /d 0 /f"#.into(),
        );
    }

    let specialize_xml: String = specialize_cmds
        .iter()
        .enumerate()
        .map(|(idx, cmd)| {
            format!(
                "        <RunSynchronousCommand wcm:action=\"add\">\n          <Order>{}</Order>\n          <Path>{}</Path>\n        </RunSynchronousCommand>",
                idx + 1,
                xml_escape(cmd)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let post_oobe_cmd = if recipe.post_oobe_rule_ids.is_empty() {
        r#"C:\ProgramData\Stratum\stratum.exe fingerprint --out C:\ProgramData\Stratum\firstboot-fingerprint.json"#.to_string()
    } else {
        r#"C:\ProgramData\Stratum\stratum.exe apply --recipe C:\ProgramData\Stratum\recipe.json --in-place"#.to_string()
    };

    let edition_comment = match recipe.edition {
        WindowsEdition::Win11Pro => "Windows 11 Pro",
        WindowsEdition::Win11Home => "Windows 11 Home",
        WindowsEdition::Win11IoTEnterpriseLtsc2024 => "Windows 11 IoT Enterprise LTSC 2024",
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Generated deterministically by Stratum ISO Compiler ({edition_comment}, profile={:?}) -->
<unattend xmlns="urn:schemas-microsoft-com:unattend" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
  <settings pass="windowsPE">
    <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <RunSynchronous>
{bypass_cmds}
      </RunSynchronous>
      <UserData>
        <AcceptEula>true</AcceptEula>
      </UserData>
    </component>
  </settings>
  <settings pass="specialize">
    <component name="Microsoft-Windows-Deployment" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <RunSynchronous>
{specialize_xml}
      </RunSynchronous>
    </component>
  </settings>
  <settings pass="oobeSystem">
    <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
      <OOBE>
        <HideEULAPage>true</HideEULAPage>
        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
        <HideWirelessSetupInOOBE>false</HideWirelessSetupInOOBE>
        <ProtectYourPC>3</ProtectYourPC>
      </OOBE>
      <UserAccounts>
        <LocalAccounts>
          <LocalAccount wcm:action="add">
            <Name>{user}</Name>
            <Group>Administrators</Group>
            <Password>
              <Value></Value>
              <PlainText>true</PlainText>
            </Password>
          </LocalAccount>
        </LocalAccounts>
      </UserAccounts>
      <FirstLogonCommands>
        <SynchronousCommand wcm:action="add">
          <Order>1</Order>
          <CommandLine>{post_oobe}</CommandLine>
          <Description>Execute Stratum deterministic post-OOBE stage</Description>
        </SynchronousCommand>
      </FirstLogonCommands>
    </component>
  </settings>
</unattend>
"#,
        recipe.profile,
        post_oobe = xml_escape(&post_oobe_cmd)
    )
}
