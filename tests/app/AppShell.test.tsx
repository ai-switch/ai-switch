import { cleanup, render, screen } from "@testing-library/react";
import { useEffect } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AppShell, type AppShellProps } from "../../src/app/AppShell";
import { assembleScreenContributions } from "../../src/app/screens/assembleScreenContributions";
import type { ScreenContribution } from "../../src/app/contributions";
vi.mock("motion/react",()=>({AnimatePresence:({children}:{children:React.ReactNode})=><>{children}</>}));
vi.mock("../../src/components/motion/MotionPrimitives",()=>({MotionPage:({children}:{children:React.ReactNode})=><div>{children}</div>}));
afterEach(cleanup);
const page=(route:string,render:()=>React.ReactNode=()=> <span>{route}</span>):ScreenContribution=>({id:`core:${route}`,route,access:{allowed:true},mount:"while-active",render});
const props=(activeScreen:string,screens:ScreenContribution[]):AppShellProps=>({activeScreen,screens,navigationDirection:"neutral",onFallback:()=>{},renderFrame:node=><main>{node}</main>,renderPersistent:(entry,active,node)=><aside key={entry.id} hidden={!active}>{node}</aside>,renderUnknown:route=><p>Unknown {route}</p>});
describe("AppShell",()=>{
 it("mounts persistent content only on first visit and keeps it through later navigation",()=>{let mounts=0,unmounts=0;function Live(){useEffect(()=>{mounts++;return()=>{unmounts++;};},[]);return <p>Live</p>;}const screens=[page("Settings"),{...page("Vibe",()=> <Live/>),mount:"after-first-visit" as const}];const {rerender}=render(<AppShell {...props("Settings",screens)}/>);expect(mounts).toBe(0);rerender(<AppShell {...props("Vibe",screens)}/>);expect(mounts).toBe(1);rerender(<AppShell {...props("Settings",screens)}/>);expect(screen.getByText("Live").closest("aside")).toHaveAttribute("hidden");rerender(<AppShell {...props("Vibe",screens)}/>);expect(mounts).toBe(1);expect(unmounts).toBe(0);});
 it("unmounts transient pages on navigation",()=>{let drops=0;function Transient(){useEffect(()=>()=>{drops++;},[]);return <span>Transient</span>;}const screens=[page("A",()=> <Transient/>),page("B")];const {rerender}=render(<AppShell {...props("A",screens)}/>);rerender(<AppShell {...props("B",screens)}/>);expect(drops).toBe(1);});
 it("never renders denied content and requests an allowed fallback",()=>{const fallback=vi.fn();const denied=page("SaaS",()=>{throw Error("must not render");});denied.access={allowed:false,fallback:"Settings"};render(<AppShell {...props("SaaS",[page("Settings"),denied])} onFallback={fallback}/>);expect(fallback).toHaveBeenCalledWith("Settings");});
 it("preserves unknown-route presentation",()=>{render(<AppShell {...props("Mystery",[page("Settings")])}/>);expect(screen.getByText("Unknown Mystery")).toBeInTheDocument();});
 it("rejects invalid extension collections while preserving legal core pages",()=>{const core=[page("Settings")];const result=assembleScreenContributions(core,[page("Settings")]);expect(result.issues.length).toBeGreaterThan(0);expect(result.screens).toEqual(core);expect(assembleScreenContributions(core,[]).issues).toEqual([]);});
 it("reports a transient screen render error through onScreenError and keeps navigation usable",()=>{const consoleError=vi.spyOn(console,"error").mockImplementation(()=>{});const onScreenError=vi.fn();const throwing=page("Bad",()=>{throw Error("screen broke");});const screens=[page("Settings"),throwing];const view=render(<AppShell {...props("Bad",screens)} onScreenError={onScreenError}/>);expect(screen.getByTestId("error-boundary-fallback")).toBeInTheDocument();expect(onScreenError).toHaveBeenCalledTimes(1);view.rerender(<AppShell {...props("Settings",screens)} onScreenError={onScreenError}/>);expect(screen.getByText("Settings")).toBeInTheDocument();consoleError.mockRestore();});
});
