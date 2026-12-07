import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SettingsContributions } from "../../src/app/settings/SettingsContributions";
import type { SettingsContribution, SettingsContributionContext } from "../../src/app/contributions";
import type { AppSettingsView } from "../../src/lib/api/types";
const context:SettingsContributionContext={settings:{} as AppSettingsView,onOpenFeature:()=>{},onOpenTab:()=>{}};
const card=(id:string,order:number):SettingsContribution=>({id:`test:${id}`,slot:"general.host",order,render:()=> <span>{id}</span>});
afterEach(cleanup);
describe("settings contributions",()=>{
  it("renders only the chosen slot in stable order without changing input",()=>{
    const cards=Object.freeze([card("last",2),card("first",1),card("second",1),{...card("hidden",0),slot:"plugins.cards" as const}]);
    const {container}=render(<SettingsContributions slot="general.host" contributions={cards} context={context}/>);
    expect(container.textContent).toBe("firstsecondlast");expect(cards.map(x=>x.id)).toEqual(["test:last","test:first","test:second","test:hidden"]);
  });
  it("does not invoke renderers for other slots and accepts no contributions",()=>{
    const {rerender,container}=render(<SettingsContributions slot="general.host" contributions={[]} context={context}/>);expect(container).toBeEmptyDOMElement();
    rerender(<SettingsContributions slot="general.host" contributions={[{...card("other",0),slot:"plugins.cards",render:()=>{throw new Error("must not render");}}]} context={context}/>);
    expect(container).toBeEmptyDOMElement();
  });
  it("lets a contribution navigate a tab without taking over core saves",()=>{
    const openTab=vi.fn();render(<SettingsContributions slot="general.host" context={{...context,onOpenTab:openTab}} contributions={[{...card("network",0),render:ctx=><button onClick={()=>ctx.onOpenTab("network")}>Network</button>}]}/>);
    fireEvent.click(screen.getByRole("button",{name:"Network"}));expect(openTab).toHaveBeenCalledWith("network");
  });
  it("retains contribution-owned error messages beside healthy cards",()=>{
    render(<SettingsContributions slot="general.host" context={context} contributions={[{...card("failed",0),render:()=> <p role="alert">Save failed</p>},card("healthy",1)]}/>);
    expect(screen.getByRole("alert")).toHaveTextContent("Save failed");expect(screen.getByText("healthy")).toBeInTheDocument();
  });
});
