import type { ScreenContribution } from "../contributions";
import { validateContributions } from "../validateContributions";
export function assembleScreenContributions(core: readonly ScreenContribution[], extensions: readonly ScreenContribution[]) {
  const screens = [...core, ...extensions];
  const issues = validateContributions({screens,navigation:[],settings:[]});
  return { screens: issues.length ? core : screens, issues };
}
