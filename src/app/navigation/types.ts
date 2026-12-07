import type { MotionDirection } from "../../components/motion/MotionPrimitives";
import type { ModalityVisibility } from "../../lib/accountModalities";
import type { ClientSetupFocus } from "../../screens/ClientSetupScreen";
export type PoolScopeFocus = { platform: string; scope: "in_pool" | "out_of_pool"; nonce: number };
export type ProviderFilterFocus = { provider: string; nonce: number };
export type CoreNavigationOptions = {
  initialScreen: string;
  accountsScreen: string;
  screenOrder: readonly string[];
  modalityVisibility: ModalityVisibility;
  imageGenerationEnabled: boolean;
};
export type CoreNavigation = {
  screen: string; navigationDirection: MotionDirection; sessionPlatform: string | null;
  sidebarCollapsed: boolean; poolScopeFocus: PoolScopeFocus | null;
  clientSetupFocus: ClientSetupFocus | null; accountProviderFocus: ProviderFilterFocus | null;
  navigate(next: string): void; replaceScreen(next: string): void; toggleSidebar(): void;
  openSessions(platform?: string | null): void; openClientSetup(focus: ClientSetupFocus): void;
  openAccountsWithProvider(provider: string): void; handleClientSetupFocusConsumed(): void;
  handleProviderFilterFocusConsumed(nonce: number): void;
  handleDeepLinkImported(platform: string, options?: { joinedPool?: boolean }): void;
  handlePoolScopeFocusConsumed(nonce: number): void;
};
