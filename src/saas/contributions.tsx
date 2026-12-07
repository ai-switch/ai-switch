import { PlugZap } from "lucide-react";
import type { NavigationItem } from "../app/contributions";
import { useSaasFeature } from "./integration";

/** Business state supplies a descriptor, never its own navigation click path. */
export function useSaasNavigationContribution(): NavigationItem | null {
  const { enabled } = useSaasFeature();
  return enabled ? {kind:"item",id:"standalone:saas",route:"SaaS",label:"SaaS",icon:PlugZap} : null;
}
