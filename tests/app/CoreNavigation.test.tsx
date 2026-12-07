import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { useCoreNavigation } from "../../src/app/navigation/useCoreNavigation";
import { createDefaultModalityVisibility } from "../../src/lib/accountModalities";
const options={initialScreen:"PoolGeneral",accountsScreen:"PoolGeneral",screenOrder:["PoolGeneral","PoolImage","Settings","Sessions","ImageGen"],modalityVisibility:createDefaultModalityVisibility(),imageGenerationEnabled:true};
describe("core navigation",()=>{
 it("uses host order for animation and clears a targeted session when ordinary navigation opens it",()=>{const {result}=renderHook(()=>useCoreNavigation(options));act(()=>result.current.openSessions("claude"));expect(result.current.sessionPlatform).toBe("claude");act(()=>result.current.navigate("Sessions"));expect(result.current.sessionPlatform).toBeNull();act(()=>result.current.navigate("PoolGeneral"));expect(result.current.navigationDirection).toBe("backward");act(()=>result.current.navigate("Unknown"));expect(result.current.navigationDirection).toBe("neutral");});
 it("keeps each host account route and only consumes the current focus nonce",()=>{const {result}=renderHook(()=>useCoreNavigation({...options,initialScreen:"Suppliers",accountsScreen:"Suppliers"}));act(()=>result.current.handleDeepLinkImported("claude",{joinedPool:true}));const first=result.current.poolScopeFocus!.nonce;act(()=>result.current.handleDeepLinkImported("gemini",{joinedPool:false}));act(()=>result.current.handlePoolScopeFocusConsumed(first));expect(result.current.screen).toBe("Suppliers");expect(result.current.poolScopeFocus).toMatchObject({platform:"codex",scope:"out_of_pool"});act(()=>result.current.handlePoolScopeFocusConsumed(result.current.poolScopeFocus!.nonce));expect(result.current.poolScopeFocus).toBeNull();});
 it("retains a newer provider focus when an older consumer finishes",()=>{const {result}=renderHook(()=>useCoreNavigation(options));act(()=>result.current.openAccountsWithProvider("one"));const nonce=result.current.accountProviderFocus!.nonce;act(()=>result.current.openAccountsWithProvider("two"));act(()=>result.current.handleProviderFilterFocusConsumed(nonce));expect(result.current.accountProviderFocus?.provider).toBe("two");});
 it("redirects hidden modalities and disabled image generation without animation",()=>{const {result,rerender}=renderHook(props=>useCoreNavigation(props),{initialProps:options});act(()=>result.current.navigate("PoolImage"));rerender({...options,modalityVisibility:{...options.modalityVisibility,image:false}});expect(result.current.screen).toBe("PoolGeneral");expect(result.current.navigationDirection).toBe("neutral");act(()=>result.current.navigate("ImageGen"));rerender({...options,imageGenerationEnabled:false});expect(result.current.screen).toBe("Settings");});
 it("retains client setup focus until consumed and toggles the sidebar",()=>{const {result}=renderHook(()=>useCoreNavigation(options));act(()=>result.current.openClientSetup({platform:"codex",clientKey:"codex"}));expect(result.current.screen).toBe("ClientSetup");expect(result.current.clientSetupFocus?.platform).toBe("codex");act(()=>result.current.handleClientSetupFocusConsumed());expect(result.current.clientSetupFocus).toBeNull();act(()=>result.current.toggleSidebar());expect(result.current.sidebarCollapsed).toBe(true);});
});

it("keeps focus-consumer and deep-link callbacks stable across unrelated renders", () => {
  const {result,rerender}=renderHook(()=>useCoreNavigation(options));
  const before=result.current;
  act(()=>result.current.toggleSidebar());rerender();
  expect(result.current.handleDeepLinkImported).toBe(before.handleDeepLinkImported);
  expect(result.current.handlePoolScopeFocusConsumed).toBe(before.handlePoolScopeFocusConsumed);
  expect(result.current.handleProviderFilterFocusConsumed).toBe(before.handleProviderFilterFocusConsumed);
  expect(result.current.handleClientSetupFocusConsumed).toBe(before.handleClientSetupFocusConsumed);
});
