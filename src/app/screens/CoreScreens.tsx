import type { ReactNode } from "react";
import type { ScreenContribution } from "../contributions";
import type { CoreNavigation } from "../navigation/types";
import { accountModalities, modalityScreenById, type AccountModality } from "../../lib/accountModalities";
import { UsageOverviewPanel } from "../../components/accounts/UsageOverviewPanel";
import { AboutScreen } from "../../screens/AboutScreen";
import { BatchesScreen } from "../../screens/BatchesScreen";
import { DashboardScreen } from "../../screens/DashboardScreen";
import { ImportsScreen } from "../../screens/ImportsScreen";
import { OperationLogScreen } from "../../screens/OperationLogScreen";
import { RequestLogScreen } from "../../screens/RequestLogScreen";
import { InsightsScreen } from "../../screens/InsightsScreen";
import { CryptoToolsScreen } from "../../screens/CryptoToolsScreen";
import { OcrScreen } from "../../screens/OcrScreen";
import { ProvidersScreen } from "../../screens/ProvidersScreen";
import { SessionsScreen } from "../../screens/SessionsScreen";
import { SettingsScreen, type SettingsScreenProps } from "../../screens/SettingsScreen";
import { TargetsScreen } from "../../screens/TargetsScreen";
import { McpScreen } from "../../screens/McpScreen";
import { SkillsScreen } from "../../screens/SkillsScreen";
import { ImageGenerationScreen } from "../../imagegen/ImageGenerationScreen";
import { ClientSetupScreen } from "../../screens/ClientSetupScreen";
import { GatewayScreen } from "../../screens/GatewayScreen";
import { TrafficScreen } from "../../screens/TrafficScreen";

export function createCoreScreens(context: {
  navigation: CoreNavigation;
  imageGenerationEnabled: boolean;
  settingsProps: SettingsScreenProps;
  renderAccounts: (modality?: AccountModality) => ReactNode;
  includeSuppliers?: boolean;
}): readonly ScreenContribution[] {
  const nav=context.navigation;
  const page=(route:string,render:()=>ReactNode):ScreenContribution=>({id:`core:${route}`,route,mount:"while-active",access:{allowed:true},render});
  return [
    ...accountModalities.map(modality=>page(modalityScreenById[modality],()=>context.renderAccounts(modality))),
    ...(context.includeSuppliers ? [page("Suppliers",()=>context.renderAccounts())] : []),
    page("Dashboard",()=> <DashboardScreen/>),page("Batches",()=> <BatchesScreen/>),page("Providers",()=> <ProvidersScreen/>),
    page("Imports",()=> <ImportsScreen/>),page("Targets",()=> <TargetsScreen/>),page("CryptoTools",()=> <CryptoToolsScreen/>),page("OCR",()=> <OcrScreen/>),
    page("Settings",()=> <SettingsScreen {...context.settingsProps}/>),page("Sessions",()=> <SessionsScreen initialPlatform={nav.sessionPlatform}/>),
    page("ClientSetup",()=> <ClientSetupScreen focus={nav.clientSetupFocus} onOpenAccounts={nav.openAccountsWithProvider} onFocusConsumed={nav.handleClientSetupFocusConsumed}/>),
    page("Log",()=> <OperationLogScreen/>),page("Insights",()=> <InsightsScreen/>),page("MCP",()=> <McpScreen/>),page("Skills",()=> <SkillsScreen/>),
    page("Stats",()=> <section className="overflow-hidden rounded-xl border border-stone-200 bg-white shadow-sm"><UsageOverviewPanel onOpenLog={()=>nav.navigate("RequestLog")} standalone/></section>),
    page("RequestLog",()=> <RequestLogScreen/>),page("Traffic",()=> <TrafficScreen onBack={()=>nav.navigate(modalityScreenById.general)}/>),page("Gateway",()=> <GatewayScreen/>),page("About",()=> <AboutScreen/>),
    {...page("ImageGen",()=> <ImageGenerationScreen/>),access:context.imageGenerationEnabled?{allowed:true}:{allowed:false,fallback:"Settings"}},
  ];
}
