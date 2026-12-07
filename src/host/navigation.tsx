import { useState } from "react";
import { BarChart3, ChevronDown, Eye, Images, Info, Network, PlugZap, ScrollText, Settings2, Sparkles } from "lucide-react";
import type { NavigationNode, NavigationItem } from "../app/contributions";
import { accountModalities, createDefaultModalityVisibility, modalityLabelKeys, modalityScreenById, type ModalityVisibility, type AccountModality } from "../lib/accountModalities";
import { useI18n } from "../lib/i18n";

export const settingsFeatureScreens = ["Sessions", "Updates", "Log"] as const;
const modalityIcons: Record<AccountModality, "codex" | "image" | "video" | "audio" | "vector"> = {general:"codex",image:"image",video:"video",audio:"audio",vector:"vector"};
export function useHostNavigation(options: { activeScreen: string; modalityVisibility: ModalityVisibility; onModalityVisibilityChange: (visibility: ModalityVisibility) => void; imageGenerationEnabled: boolean }): readonly NavigationNode[] {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const item = (route: string, label: string, icon: NavigationItem["icon"], extra: Partial<NavigationItem> = {}): NavigationItem => ({kind:"item",id:`core:${route}`,route,label,icon,...extra});
  const headerActions = <div className="relative">
    <button aria-expanded={open} aria-label={t("layout.modalityVisibility")} className="inline-flex items-center gap-0.5 rounded p-0.5 text-stone-400 hover:bg-white/70 hover:text-stone-700" onClick={()=>setOpen(value=>!value)} title={t("layout.modalityVisibility")} type="button">
      <Settings2 aria-hidden="true" className="h-3.5 w-3.5"/><ChevronDown aria-hidden="true" className={`h-3 w-3 motion-control ${open?"rotate-180":""}`}/>
    </button>
    {open && <div className="absolute right-0 top-full z-50 mt-1 w-48 rounded-lg border border-stone-200 bg-white p-2 shadow-lg">
      {accountModalities.map(modality=><label className="flex items-center gap-2 px-2 py-1.5 text-[12px] text-stone-700" key={modality}><input aria-label={t("settings.modalityVisibility.show",{modality:t(modalityLabelKeys[modality])})} checked={options.modalityVisibility[modality]} className="accent-blue-600" onChange={event=>options.onModalityVisibilityChange({...options.modalityVisibility,[modality]:event.target.checked})} type="checkbox"/>{t(modalityLabelKeys[modality])}</label>)}
      <button className="mt-1 w-full border-t border-stone-100 px-2 pt-2 text-left text-[11px] font-semibold text-blue-700" onClick={()=>options.onModalityVisibilityChange(createDefaultModalityVisibility())} type="button">{t("layout.restoreModalityVisibility")}</button>
    </div>}
  </div>;
  return [
    {kind:"group",id:"core:modalities",label:t("layout.modalities"),headerActions,items:accountModalities.map(modality=>item(modalityScreenById[modality],t(modalityLabelKeys[modality]),modalityIcons[modality],{variant:"primary",visible:options.modalityVisibility[modality]}))},
    {kind:"group",id:"core:system",label:t("layout.system"),items:[
      item("Stats",t("nav.stats"),BarChart3),item("RequestLog",t("nav.requestLog"),ScrollText),item("Insights",t("nav.insights"),Eye),
      item("ImageGen",t("nav.imagegen"),Images,{visible:options.imageGenerationEnabled}),item("Gateway",t("nav.gateway"),Network),
      item("Traffic",t("nav.traffic"),Network),item("MCP",t("nav.mcp"),PlugZap),item("Skills",t("nav.skills"),Sparkles),
      item("Settings",t("nav.settings"),Settings2,{activeFor:settingsFeatureScreens}),item("About",t("nav.about"),Info),
    ]},
  ];
}
