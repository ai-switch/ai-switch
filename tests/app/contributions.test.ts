import { describe, expect, it } from "vitest";
import type { ScreenContribution, NavigationNode, NavigationItem, SettingsContribution } from "../../src/app/contributions";
import { validateContributions } from "../../src/app/validateContributions";

const page = (route: string, extra: Partial<ScreenContribution> = {}): ScreenContribution => ({
  id: `core:${route}`, route, access: { allowed: true }, mount: "while-active", render: () => null, ...extra,
});
const nav = (route: string): NavigationItem => ({ kind: "item", id: "nav:item", route, label: route, icon: "codex" });
const validate = (screens: readonly ScreenContribution[], navigation: readonly NavigationNode[] = [], settings: readonly SettingsContribution[] = []) => validateContributions({ screens, navigation, settings });
describe("static contributions", () => {
  it("accepts empty collections", () => expect(validate([])).toEqual([]));
  it("keeps hidden navigation independent of screen access and never renders while validating", () => {
    const screen = page("SaaS", { render: () => { throw new Error("must not render"); } });
    expect(validate([screen], [{ ...nav("SaaS"), visible: false }])).toEqual([]);
    expect(screen.access).toEqual({ allowed: true });
  });
  it("reports duplicate screen ids and routes without throwing", () => {
    expect(validate([page("Settings"), page("Settings")])).toEqual([
      { code: "duplicate-id", id: "core:Settings" },
      { code: "duplicate-route", id: "core:Settings", target: "Settings" },
    ]);
  });
  it("detects duplicate navigation ids between groups and children", () => {
    expect(validate([page("Settings")], [{kind:"group",id:"nav:item",label:"Group",items:[nav("Settings") as Extract<NavigationNode,{kind:"item"}>]}]))
      .toEqual([{ code: "duplicate-id", id: "nav:item" }]);
  });
  it("checks unknown routes even for hidden items and activeFor aliases", () => {
    expect(validate([page("Settings")], [{...nav("Missing"),visible:false,activeFor:["AlsoMissing"]}]))
      .toEqual([{code:"unknown-route",id:"nav:item",target:"Missing"},{code:"unknown-route",id:"nav:item",target:"AlsoMissing"}]);
  });
  it("accepts a denied screen only when its fallback is an allowed registered route", () => {
    expect(validate([page("ImageGen", {access:{allowed:false,fallback:"Settings"}}), page("Settings")])).toEqual([]);
  });
  it.each(["Missing", "ImageGen", "Denied"])("rejects missing/self/chained fallback %s", fallback => {
    const issues=validate([page("ImageGen",{access:{allowed:false,fallback}}),page("Denied",{access:{allowed:false,fallback:"Settings"}}),page("Settings")]);
    expect(issues).toContainEqual({code:"invalid-fallback",id:"core:ImageGen",target:fallback});
  });
  it("rejects fallback cycles", () => {
    expect(validate([page("A",{access:{allowed:false,fallback:"B"}}),page("B",{access:{allowed:false,fallback:"A"}})]).map(x=>x.code)).toEqual(["invalid-fallback","invalid-fallback"]);
  });
  it("uses separate id scopes for screens/navigation/settings, but rejects duplicate settings ids", () => {
    const settings: SettingsContribution = {id:"core:Settings",slot:"general.host",order:0,render:()=>null};
    expect(validate([page("Settings")],[{...nav("Settings"),id:"core:Settings"}],[settings])).toEqual([]);
    expect(validate([] ,[],[settings,settings])).toEqual([{code:"duplicate-id",id:"core:Settings"}]);
  });
  it("does not mutate frozen inputs", () => {
    const screens=Object.freeze([Object.freeze(page("Settings"))]);
    expect(validate(screens)).toEqual([]);
  });
});
