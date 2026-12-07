import { NavigationItem } from "../app/navigation/NavigationItem";
import { useSaasNavigationContribution } from "./contributions";

/** Compatibility export; the application passes descriptors through its layout. */
export function SaasNavigationItem(props: { activeScreen: string; collapsed: boolean; onNavigate: (screen: string) => void }) {
  const item = useSaasNavigationContribution();
  return item ? <NavigationItem item={item} {...props} /> : null;
}
