declare module "virtual:site-summary" {
  export const ruleCount: number;
  export const myths: { claim: string; verdict: string; truth: string; source?: string }[];
}
