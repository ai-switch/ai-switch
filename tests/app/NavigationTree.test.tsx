import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { NavigationTree } from "../../src/app/navigation/NavigationTree";
import type { NavigationItem, NavigationNode } from "../../src/app/contributions";

const item: NavigationItem = {kind:"item",id:"test:settings",route:"Settings",label:"Settings",icon:"codex",activeFor:["Log"]};
afterEach(cleanup);
describe("NavigationTree",()=>{
  it("renders no entries for empty or hidden contributions",()=>{
    const {rerender,container}=render(<NavigationTree nodes={[]} activeScreen="Settings" collapsed={false} onNavigate={()=>{}}/>);
    expect(container.textContent).toBe("");
    rerender(<NavigationTree nodes={[{...item,visible:false},{kind:"group",id:"test:hidden",label:"Hidden",visible:false,items:[item]}]} activeScreen="Settings" collapsed={false} onNavigate={()=>{}}/>);
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
  it("uses active aliases and responds to label changes without remounting the button",()=>{
    const {rerender}=render(<NavigationTree nodes={[item]} activeScreen="Log" collapsed={false} onNavigate={()=>{}}/>);
    const button=screen.getByRole("button",{name:"Settings"});
    expect(button).toHaveAttribute("aria-current","page");
    rerender(<NavigationTree nodes={[{...item,label:"设置"}]} activeScreen="Settings" collapsed onNavigate={()=>{}}/>);
    expect(screen.getByRole("button",{name:"设置"})).toBe(button);
    expect(button).toHaveAttribute("title","设置");
    expect(screen.getByText("设置")).toHaveClass("sr-only");
  });
  it("supports keyboard navigation and preserves item order",async()=>{
    const onNavigate=vi.fn();
    render(<NavigationTree nodes={[item,{...item,id:"test:next",route:"Next",label:"Next"}]} activeScreen="Other" collapsed={false} onNavigate={onNavigate}/>);
    expect(screen.getAllByRole("button").map(b=>b.textContent?.replace("/", "").trim())).toEqual(["Settings","Next"]);
    screen.getByRole("button",{name:"Settings"}).focus();
    await userEvent.keyboard("{Enter}");
    expect(onNavigate).toHaveBeenCalledOnce();
    expect(onNavigate).toHaveBeenCalledWith("Settings");
  });
  it("expands a controlled group without navigating and renders header actions",()=>{
    const navigate=vi.fn();
    function Fixture(){const [expanded,setExpanded]=useState(false);const nodes:NavigationNode[]=[{kind:"group",id:"test:group",label:"Other",collapsible:true,expanded,onToggle:()=>setExpanded(!expanded),headerActions:<span>Header action</span>,items:[item]}];return <NavigationTree nodes={nodes} activeScreen="Settings" collapsed={false} onNavigate={navigate}/>;}
    render(<Fixture/>);
    expect(screen.queryByRole("button",{name:"Settings"})).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button",{name:"Other"}));
    expect(screen.getByRole("button",{name:"Other"})).toHaveAttribute("aria-expanded","true");
    expect(screen.getByRole("button",{name:"Settings"})).toBeInTheDocument();
    expect(screen.getByText("Header action")).toBeInTheDocument();
    expect(navigate).not.toHaveBeenCalled();
  });
});
