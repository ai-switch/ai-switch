import { describe, expect, it, vi } from "vitest";
import { createSettingsUpdater } from "../../src/lib/api/settingsUpdates";
import type { AppSettings, AppSettingsView } from "../../src/lib/api/types";
vi.mock("../../src/lib/api/client",()=>({getSettings:vi.fn(),saveSettings:vi.fn()}));
const initial = (): AppSettingsView => ({ language:"zh-CN",theme:"system",image_generation_enabled:false,notification_config_json:'{"channels":[]}',ccswitch_deeplink_compat_supported:false } as AppSettingsView);
function deferred(){let resolve!:()=>void;const promise=new Promise<void>(r=>{resolve=r;});return {promise,resolve};}
describe("settings patch queue",()=>{
  it("serializes writes and reads fresh values when each queued operation starts",async()=>{
    let saved=initial();let readCount=0;const gate=deferred();const entered=deferred();
    const update=createSettingsUpdater({read:async()=>{readCount++;return {...saved};},write:async value=>{if(readCount===1){entered.resolve();await gate.promise;}saved={...value};return saved;}});
    const first=update({image_generation_enabled:true});const second=update({language:"en"});
    await entered.promise;expect(readCount).toBe(1);gate.resolve();await Promise.all([first,second]);
    expect(readCount).toBe(2);expect(saved).toMatchObject({image_generation_enabled:true,language:"en",theme:"system"});
    expect(saved).not.toHaveProperty("ccswitch_deeplink_compat_supported");
  });
  it("evaluates function patches against the last successfully saved JSON",async()=>{
    let saved=initial();const update=createSettingsUpdater({read:async()=>({...saved}),write:async value=>(saved=value)});
    const append=(channel:string)=>update(latest=>({notification_config_json:JSON.stringify({channels:[...JSON.parse(latest.notification_config_json!).channels,channel]})}));
    await Promise.all([append("one"),append("two")]);
    expect(JSON.parse(saved.notification_config_json!)).toEqual({channels:["one","two"]});
  });
  it("continues after a rejected write without publishing the failed patch",async()=>{
    let saved=initial();let attempt=0;const update=createSettingsUpdater({read:async()=>({...saved}),write:async value=>{if(++attempt===1)throw new Error("disk full");return saved=value;}});
    const first=update({theme:"dark"});const failed=expect(first).rejects.toThrow("disk full");const next=update({language:"en"});await failed;await next;
    expect(saved).toMatchObject({theme:"system",language:"en"});
  });
  it("does not write after read failure, and recovers for the next operation",async()=>{
    let reads=0;let saved=initial();const writes:AppSettings[]=[];
    const update=createSettingsUpdater({read:async()=>{if(++reads===1)throw new Error("read failed");return saved;},write:async value=>{writes.push(value);return saved=value;}});
    await expect(update({language:"fr"})).rejects.toThrow("read failed");expect(writes).toEqual([]);
    await update({language:"en"});expect(writes).toHaveLength(1);expect(saved.language).toBe("en");
  });
  it("rejects a throwing patch but does not poison the queue",async()=>{
    let saved=initial();const update=createSettingsUpdater({read:async()=>saved,write:async value=>(saved=value)});
    await expect(update(()=>{throw new Error("bad patch");})).rejects.toThrow("bad patch");await update({theme:"dark"});expect(saved.theme).toBe("dark");
  });
  it("does not mutate the loaded view or the patch",async()=>{
    const view=Object.freeze(initial());const patch=Object.freeze({language:"en"});let saved:AppSettings|undefined;
    const update=createSettingsUpdater({read:async()=>view,write:async value=>{saved=value;return value;}});await update(patch);
    expect(view.language).toBe("zh-CN");expect(view.ccswitch_deeplink_compat_supported).toBe(false);expect(saved?.language).toBe("en");
  });
});
