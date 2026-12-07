import { useCallback, useEffect, useRef, useState } from "react";
import { resolveVisibleModalityScreen } from "../../lib/accountModalities";
import type { MotionDirection } from "../../components/motion/MotionPrimitives";
import type { ClientSetupFocus } from "../../screens/ClientSetupScreen";
import type { CoreNavigation, CoreNavigationOptions, PoolScopeFocus, ProviderFilterFocus } from "./types";

export function useCoreNavigation(options: CoreNavigationOptions): CoreNavigation {
  const [screen, setScreen] = useState(options.initialScreen);
  const current = useRef(options.initialScreen);
  const nonce = useRef(0);
  const nextNonce = useCallback(() => (nonce.current = Math.max(Date.now(), nonce.current + 1)), []);
  const [navigationDirection, setDirection] = useState<MotionDirection>("neutral");
  const [sessionPlatform, setSessionPlatform] = useState<string | null>(null);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [poolScopeFocus, setPoolScopeFocus] = useState<PoolScopeFocus | null>(null);
  const [accountProviderFocus, setProviderFocus] = useState<ProviderFilterFocus | null>(null);
  const [clientSetupFocus, setClientSetupFocus] = useState<ClientSetupFocus | null>(null);
  const changeScreen = useCallback((next: string, direction: MotionDirection) => {
    current.current = next;
    setScreen(next);
    setDirection(direction);
  }, []);
  const replaceScreen = useCallback((next: string) => changeScreen(next, "neutral"), [changeScreen]);
  useEffect(() => {
    const next = resolveVisibleModalityScreen(screen, options.modalityVisibility);
    if (next !== screen) replaceScreen(next);
  }, [screen, options.modalityVisibility, replaceScreen]);
  useEffect(() => {
    if (screen === "ImageGen" && !options.imageGenerationEnabled) replaceScreen("Settings");
  }, [screen, options.imageGenerationEnabled, replaceScreen]);

  const navigate = useCallback((next: string) => {
    const previous = options.screenOrder.indexOf(current.current);
    const index = options.screenOrder.indexOf(next);
    if (next === "Sessions") setSessionPlatform(null);
    changeScreen(next, previous < 0 || index < 0 ? "neutral" : index >= previous ? "forward" : "backward");
  }, [options.screenOrder, changeScreen]);
  const toggleSidebar = useCallback(() => setSidebarCollapsed(value => !value), []);
  const openSessions = useCallback((platform?: string | null) => {
    setSessionPlatform(platform ?? null);
    changeScreen("Sessions", "forward");
  }, [changeScreen]);
  const openClientSetup = useCallback((focus: ClientSetupFocus) => {
    setClientSetupFocus(focus);
    changeScreen("ClientSetup", "forward");
  }, [changeScreen]);
  const handleClientSetupFocusConsumed = useCallback(() => setClientSetupFocus(null), []);
  const openAccountsWithProvider = useCallback((provider: string) => {
    setProviderFocus({ provider, nonce: nextNonce() });
    changeScreen(options.accountsScreen, "forward");
  }, [nextNonce, options.accountsScreen, changeScreen]);
  const handleProviderFilterFocusConsumed = useCallback((value: number) => {
    setProviderFocus(current => current?.nonce === value ? null : current);
  }, []);
  const handleDeepLinkImported = useCallback((_platform: string, focus?: { joinedPool?: boolean }) => {
    setPoolScopeFocus({ platform: "codex", scope: focus?.joinedPool ? "in_pool" : "out_of_pool", nonce: nextNonce() });
    changeScreen(options.accountsScreen, "forward");
  }, [nextNonce, options.accountsScreen, changeScreen]);
  const handlePoolScopeFocusConsumed = useCallback((value: number) => {
    setPoolScopeFocus(current => current?.nonce === value ? null : current);
  }, []);
  return {
    screen, navigationDirection, sessionPlatform, sidebarCollapsed, poolScopeFocus, accountProviderFocus, clientSetupFocus,
    navigate, replaceScreen, toggleSidebar, openSessions, openClientSetup, openAccountsWithProvider,
    handleClientSetupFocusConsumed, handleProviderFilterFocusConsumed, handleDeepLinkImported, handlePoolScopeFocusConsumed,
  };
}
