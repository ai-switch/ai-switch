import { QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { AppShell } from "../app/AppShell";
import { createCoreScreens } from "../app/screens/CoreScreens";
import { assembleScreenContributions } from "../app/screens/assembleScreenContributions";
import { useCoreNavigation } from "../app/navigation/useCoreNavigation";
import { DeepLinkImportDialog } from "../components/deeplink/DeepLinkImportDialog";
import { LowDiskSpaceBanner } from "../components/system/LowDiskSpaceBanner";
import { AppLayout } from "../components/layout/AppLayout";
import { ThemeSync } from "../components/theme/ThemeSync";
import { MotionProvider } from "../components/motion/MotionPrimitives";
import { I18nProvider } from "../lib/i18n";
import { createQueryClient } from "../lib/query/queryClient";
import { modalityScreenById, readModalityVisibility, writeModalityVisibility, type ModalityVisibility } from "../lib/accountModalities";
import { CodexChannelsScreen } from "../screens/CodexChannelsScreen";
import { useHostSettingsContributions } from "./settings";
import { motion } from "motion/react";
import type { ScreenContribution, NavigationNode } from "../app/contributions";
import { useI18n } from "../lib/i18n";
import { reportFrontendDiagnostic } from "./desktopUi";
import { WebAuthGate } from "../components/auth/WebAuthGate";
import { AutoUpdatePrompt } from "../components/updates/AutoUpdatePrompt";
import { getSettings } from "../lib/api/client";
import { isDesktop, isLocalWebDevRuntime } from "../lib/transport";
import { VibeScreen } from "../screens/VibeScreen";
import { UpdatesScreen } from "../screens/UpdatesScreen";
import { SaasAdmin, SaasFeatureProvider, SaasSettingsExtension, useSaasFeature, useSaasNavigationContribution } from "../saas";

const queryClient=createQueryClient();
const screenOrder=[...Object.values(modalityScreenById),"Suppliers","Dashboard","Batches","Providers","Imports","Targets","CryptoTools","OCR","Settings","SaaS","ImageGen","Sessions","Insights","ClientSetup","Updates","Log","MCP","Skills","Stats","RequestLog","Traffic","Gateway","About","Vibe"];
const canSkipWebAuthGate=()=>isDesktop()||isLocalWebDevRuntime();
export function HostApp(){return <SaasFeatureProvider><HostContent/></SaasFeatureProvider>;}
function HostContent(){
  const {t}=useI18n();
  const {refresh:refreshSaas}=useSaasFeature();
  const saasNavigation=useSaasNavigationContribution();
  const [webReady,setWebReady]=useState(canSkipWebAuthGate);
  const [imageGenerationEnabled,setImageGenerationEnabled]=useState(false);
  const [modalityVisibility,setModalityVisibility]=useState<ModalityVisibility>(readModalityVisibility);
  const nav=useCoreNavigation({initialScreen:"Suppliers",accountsScreen:"Suppliers",screenOrder,modalityVisibility,imageGenerationEnabled});
  const settingsContributions=useHostSettingsContributions({onImageGenerationEnabledChange:setImageGenerationEnabled,pluginSettings:<SaasSettingsExtension onConfigChanged={refreshSaas}/>});
  useEffect(()=>{setWebReady(canSkipWebAuthGate());},[]);
  useEffect(()=>{if(webReady)void refreshSaas();},[webReady,refreshSaas]);
  useEffect(()=>{if(!webReady)return;let active=true;getSettings().then(settings=>{if(active)setImageGenerationEnabled(settings.image_generation_enabled);}).catch(()=>{if(active)setImageGenerationEnabled(false);});return()=>{active=false;};},[webReady]);
  useEffect(()=>{writeModalityVisibility(modalityVisibility);},[modalityVisibility]);
  const core=createCoreScreens({navigation:nav,imageGenerationEnabled,includeSuppliers:true,settingsProps:{contributions:settingsContributions,onOpenFeature:nav.navigate,modalityVisibility,onModalityVisibilityChange:(modality,visible)=>setModalityVisibility(current=>({...current,[modality]:visible}))},
    renderAccounts:modality=><CodexChannelsScreen hideSegmentTabs={modality!==undefined} modality={modality} onOpenClientSetup={(platform,clientKey)=>nav.openClientSetup({platform,clientKey})} onOpenSessions={nav.openSessions} onOpenTraffic={()=>nav.navigate("Traffic")} onPoolScopeFocusConsumed={nav.handlePoolScopeFocusConsumed} onProviderFilterFocusConsumed={nav.handleProviderFilterFocusConsumed} poolScopeFocus={nav.poolScopeFocus} providerFilterFocus={nav.accountProviderFocus} sidebarCollapsed={nav.sidebarCollapsed}/>,
  });
  // 独立版专属页面作为扩展导航注入，保留可达性而不进入扁平主导航。
  const standaloneNav:NavigationNode[]=[
    {kind:"item",id:"standalone:updates",route:"Updates",label:t("nav.updates"),icon:"codex"},
    {kind:"item",id:"standalone:vibe",route:"Vibe",label:t("layout.switchToVibe"),icon:"codex"},
  ];
  const navExtensions:NavigationNode[]=[...(saasNavigation?[saasNavigation]:[]),...standaloneNav];
  const extensions:ScreenContribution[]=[
    {id:"standalone:saas",route:"SaaS",access:{allowed:true},mount:"while-active",render:()=> <SaasAdmin onConfigChanged={()=>void refreshSaas()}/>},
    {id:"standalone:updates",route:"Updates",access:{allowed:true},mount:"while-active",render:()=> <UpdatesScreen/>},
    {id:"standalone:vibe",route:"Vibe",access:{allowed:true},mount:"after-first-visit",render:()=> <VibeScreen onExitVibe={()=>nav.navigate(modalityScreenById.general)}/>},
  ];
  const assembled=assembleScreenContributions(core,extensions);
  return <QueryClientProvider client={queryClient}><I18nProvider>{webReady && <ThemeSync/>}<MotionProvider>
    <DeepLinkImportDialog onImported={nav.handleDeepLinkImported}/><AutoUpdatePrompt/>
    {webReady && <LowDiskSpaceBanner/>}
    {!webReady ? <WebAuthGate onAuthenticated={()=>{queryClient.clear();setWebReady(true);}}/> : <>
      {assembled.issues.length>0 && <p role="alert">Invalid application extensions</p>}
      <AppShell activeScreen={nav.screen} screens={assembled.screens} navigationDirection={nav.navigationDirection} onFallback={nav.replaceScreen}
        onScreenError={()=>reportFrontendDiagnostic("screen-render")}
        renderUnknown={route=><div className="rounded-2xl border border-stone-200 bg-white/80 p-5 text-sm text-stone-500 shadow-sm">{route}</div>}
        renderPersistent={(_entry,active,content)=><motion.div aria-hidden={!active} className={active?"vibe-host":"vibe-host vibe-host--inactive"} animate={active?{opacity:1,scale:1}:{opacity:0,scale:0.985}} initial={{opacity:0,scale:0.985}} transition={{duration:0.3,ease:[0.22,1,0.36,1]}}>{content}</motion.div>}
        renderFrame={content=><AppLayout activeScreen={nav.screen} onNavigate={nav.navigate} onToggleSidebar={nav.toggleSidebar} sidebarCollapsed={nav.sidebarCollapsed} navigationExtensions={navExtensions} onOpenVibe={()=>nav.navigate("Vibe")} modalityVisibility={modalityVisibility} onModalityVisibilityChange={setModalityVisibility} imageGenerationEnabled={imageGenerationEnabled}>{content}</AppLayout>}/>
    </>}
  </MotionProvider></I18nProvider></QueryClientProvider>;
}
