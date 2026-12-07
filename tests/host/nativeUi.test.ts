import { beforeEach, describe, expect, it, vi } from "vitest";
import { openFileDialog, saveFileDialog, getWindowTopBounds } from "../../src/lib/nativeUi";
import { open,save } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
const host=vi.hoisted(()=>({tauri:false}));
vi.mock("@tauri-apps/plugin-dialog",()=>({open:vi.fn(),save:vi.fn()}));
vi.mock("@tauri-apps/api/core",()=>({invoke:vi.fn()}));
vi.mock("../../src/lib/transport/detect",()=>({isTauriRuntime:()=>host.tauri}));
beforeEach(()=>{vi.resetAllMocks();host.tauri=false;});
describe("host UI ports",()=>{
 it("forwards file-dialog choices and options without changing them",async()=>{const options={multiple:true,title:"Choose JSON",filters:[{name:"JSON",extensions:["json"]}]};vi.mocked(open).mockResolvedValue(["one.json","two.json"]);expect(await openFileDialog(options)).toEqual(["one.json","two.json"]);expect(open).toHaveBeenCalledWith(options);});
 it("preserves cancellation and save errors",async()=>{const options={defaultPath:"ai-switch-diagnostics.jsonl.br",filters:[{name:"Diagnostics",extensions:["br"]}]};vi.mocked(save).mockResolvedValue(null);expect(await saveFileDialog(options)).toBeNull();expect(save).toHaveBeenCalledWith(options);vi.mocked(save).mockRejectedValueOnce(new Error("denied"));await expect(saveFileDialog(options)).rejects.toThrow("denied");});
 it("does not query native window bounds for web/plugin hosts",async()=>{expect(await getWindowTopBounds()).toBeNull();expect(invoke).not.toHaveBeenCalled();});
});describe("standalone window bounds",()=>{
 it.each([[{workArea:{position:{y:30}},position:{y:10}},30],[{position:{y:10}},10],[null,0]])("retains monitor origin priority",async(monitor,expected)=>{host.tauri=true;vi.mocked(invoke).mockImplementation(async command=>(command==="plugin:window|outer_position"?{y:12}:monitor) as never);expect(await getWindowTopBounds()).toEqual({y:12,monitorTop:expected});});
 it("propagates bridge errors to the original toolbar fallback",async()=>{host.tauri=true;vi.mocked(invoke).mockRejectedValue(new Error("window unavailable"));await expect(getWindowTopBounds()).rejects.toThrow("window unavailable");});
});
