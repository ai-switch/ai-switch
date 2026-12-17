import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { QueryClient } from "@tanstack/react-query";
import { HostApp } from "../../src/host/HostApp";
const state=vi.hoisted(()=>({calls:[] as string[],desktop:false}));
vi.mock("../../src/lib/transport",()=>({isDesktop:()=>state.desktop,isLocalWebDevRuntime:()=>false,getTransport:()=>({call:async()=>null,subscribe:async()=>()=>{},isDesktop:()=>state.desktop})}));
vi.mock("../../src/lib/api/client",()=>({getSettings:async()=>{state.calls.push("settings");return {image_generation_enabled:false};}}));
vi.mock("../../src/saas/api",()=>({adminCall:async()=>{state.calls.push("saas");return {enabled:false};}}));
vi.mock("../../src/components/auth/WebAuthGate",()=>({WebAuthGate:({onAuthenticated}:{onAuthenticated:()=>void})=><button onClick={onAuthenticated}>Authenticate</button>}));
vi.mock("../../src/components/deeplink/DeepLinkImportDialog",()=>({DeepLinkImportDialog:()=>null}));
vi.mock("../../src/components/updates/AutoUpdatePrompt",()=>({AutoUpdatePrompt:()=>null}));
vi.mock("../../src/components/system/LowDiskSpaceBanner",()=>({LowDiskSpaceBanner:()=>{state.calls.push("disk");return null;}}));
vi.mock("../../src/screens/PluginsScreen",()=>({PluginsScreen:({onOpenProvider}:{onOpenProvider:(provider:string)=>void})=><button onClick={()=>onOpenProvider("demo:main")}>Open provider accounts</button>}));
vi.mock("../../src/screens/UpdatesScreen",()=>({UpdatesScreen:()=> <p>Updates</p>}));
vi.mock("../../src/saas/admin",()=>({SaasAdmin:()=> <p>SaaS management</p>}));
vi.mock("../../src/app/screens/CoreScreens",()=>({createCoreScreens:({navigation}:{navigation:{navigate:(s:string)=>void}})=>[{id:"core:Suppliers",route:"Suppliers",access:{allowed:true},mount:"while-active",render:()=>{state.calls.push("core");return <><button onClick={()=>navigation.navigate("SaaS")}>Manage via allowed route</button><button onClick={()=>navigation.navigate("Plugins")}>Visit plugin center</button></>;}}]}));
beforeEach(()=>{state.calls=[];state.desktop=false;window.localStorage.clear();});
it("does not mount protected content before auth and clears cache before first protected requests",async()=>{
 const original=QueryClient.prototype.clear;const clear=vi.spyOn(QueryClient.prototype,"clear").mockImplementation(function(this:QueryClient){state.calls.push("clear");original.call(this);});
 try{render(<HostApp/>);expect(screen.getByRole("button",{name:"Authenticate"})).toBeInTheDocument();expect(state.calls).toEqual([]);fireEvent.click(screen.getByRole("button",{name:"Authenticate"}));await screen.findByRole("button",{name:"Manage via allowed route"});expect(state.calls[0]).toBe("clear");await waitFor(()=>expect(state.calls).toContain("settings"));expect(state.calls).toContain("saas");expect(state.calls).toContain("disk");}finally{clear.mockRestore();}
});
it("keeps the SaaS management route accessible when its menu contribution is disabled",async()=>{
 state.desktop=true;render(<HostApp/>);expect(screen.queryByRole("button",{name:"SaaS"})).not.toBeInTheDocument();fireEvent.click(await screen.findByRole("button",{name:"Manage via allowed route"}));expect(await screen.findByText("SaaS management")).toBeInTheDocument();
});
it("mounts the plugin center from the host and routes back to supplier accounts",async()=>{
 state.desktop=true;render(<HostApp/>);
 fireEvent.click(await screen.findByRole("button",{name:"Visit plugin center"}));
 fireEvent.click(await screen.findByRole("button",{name:"Open provider accounts"}));
 expect(await screen.findByRole("button",{name:"Visit plugin center"})).toBeInTheDocument();
});
it("does not expose the legacy Vibe terminal entry in the host navigation",async()=>{
 state.desktop=true;render(<HostApp/>);
 expect(screen.queryByRole("button",{name:/Vibe|终端/})).not.toBeInTheDocument();
});
