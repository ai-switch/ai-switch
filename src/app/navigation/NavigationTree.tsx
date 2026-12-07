import { ChevronDown, Layers3 } from "lucide-react";
import type { NavigationNode } from "../contributions";
import { NavigationItem } from "./NavigationItem";
export function NavigationTree({nodes,activeScreen,collapsed,onNavigate}:{nodes:readonly NavigationNode[];activeScreen:string;collapsed:boolean;onNavigate:(screen:string)=>void}){
  return <>{nodes.filter(node=>node.visible!==false).map(node=>{
    if(node.kind==="item") return <NavigationItem key={node.id} item={node} activeScreen={activeScreen} collapsed={collapsed} onNavigate={onNavigate}/>;
    const active=node.items.some(item=>item.visible!==false && (item.route===activeScreen || item.activeFor?.includes(activeScreen)));
    const Icon=node.icon ?? Layers3;
    return <section key={node.id} className={node.collapsible ? undefined : "space-y-1"}>
      {node.collapsible ? <>
        <button type="button" aria-expanded={!!node.expanded} aria-label={node.label} title={node.label} onClick={node.onToggle}
          className={`group relative flex w-full items-center rounded-xl border py-2 text-left text-[13px] motion-control duration-150 focus:outline-none focus-visible:ring-2 focus-visible:ring-blue-400 ${collapsed?"justify-center px-0":"justify-between px-3"} ${active?"border-stone-300 bg-stone-100 text-stone-950 shadow-sm":"border-transparent bg-transparent text-stone-600 hover:bg-stone-100 hover:text-stone-950"}`}>
          <span className="relative z-10 flex min-w-0 items-center gap-2"><span className={`h-1.5 w-1.5 shrink-0 rounded-full ${collapsed?"hidden":""} ${active?"bg-amber-500":"bg-stone-300 group-hover:bg-stone-400"}`}/><Icon aria-hidden="true" className="h-4 w-4 shrink-0 text-stone-500"/><span className={`truncate font-medium ${collapsed?"sr-only":""}`}>{node.label}</span></span>
          <ChevronDown aria-hidden="true" className={`h-3.5 w-3.5 motion-control ${collapsed?"hidden":""} ${node.expanded?"rotate-180":""}`}/>
        </button>{node.headerActions}
      </> : <div className={`flex items-center justify-between px-2 pb-1 ${collapsed?"hidden":""}`}><p className={`text-[11px] font-semibold uppercase tracking-wide text-stone-400 ${collapsed?"hidden":""}`}>{node.label}</p>{node.headerActions}</div>}
      {(!node.collapsible || node.expanded) && <div className={node.collapsible ? "space-y-1 pl-3":"space-y-1"}>{node.items.map(item=><NavigationItem key={item.id} item={item} activeScreen={activeScreen} collapsed={collapsed} onNavigate={onNavigate}/>)}</div>}
    </section>;
  })}</>;
}
