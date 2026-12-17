import {describe,expect,it} from "vitest";
import { providerChoices, initialProviderDraft, reduceProviderDraft, draftForSave } from "../src/lib/providerDraft";
import type { ProviderCatalog, ProviderMatch } from "../src/lib/api/types";

const p = {id:"demo:main",kind:"api" as const,label:"Demo",pack_id:"demo",available:true,hosts:[],features:[],presets:[],template_version:1};
const catalog:ProviderCatalog={revision:"rev1", providers:[p], stored_ids:["missing:main"], warnings:[]};
const match:ProviderMatch={status:"unique",selected:p.id,candidates:[p.id],revision:"rev1",reason:"exact_host"};
const state=initialProviderDraft("create-1","https://example.test","rev1");
const matched={type:"match" as const, scope:state.scope, result:match};

describe("per-account provider draft",()=>{
  it("manual_beats_late_match",()=>{
    const manual=reduceProviderDraft(state,{type:"manual",value:"custom"});
    expect(reduceProviderDraft(manual,matched).selected).toBe("custom");
    expect(reduceProviderDraft(state,matched).selected).toBe(p.id);
  });
  it("existing_is_suggestion_only",()=>{
    const existing=initialProviderDraft("edit-a",state.baseUrl,"rev1","custom");
    const next=reduceProviderDraft(existing,{...matched,scope:existing.scope});
    expect(next.selected).toBe("custom");
    expect(next.suggestion).toBe(p.id);
  });
  it("switching_draft_drops_stale_result",()=>{
    for(const current of [initialProviderDraft("create-2",state.baseUrl,"rev1"),initialProviderDraft("create-1","https://other.test","rev1"),initialProviderDraft("create-1",state.baseUrl,"rev2")]){
      expect(reduceProviderDraft(current,matched)).toEqual(current);
    }
  });
  it("two_keys_get_independent_drafts",()=>{
    const input={base_url:state.baseUrl,selection:"auto" as const,provider:p.id,template_version:1,changes:[{id:"wallet",driver:"new_api",enabled:true}]};
    const preview={revision:"rev1",base_revision:"base",changes:[],conflicts:[],template_version:1};
    const a=draftForSave(input,preview), b=draftForSave(input,preview);
    a.changes[0].enabled=false;
    expect(b.changes[0].enabled).toBe(true);
    expect(()=>draftForSave(input,{...preview,conflicts:["conflict"]})).toThrow();
  });
  it("keeps built-ins and missing references even without a catalog",()=>{
    const ids=providerChoices(catalog,catalog.stored_ids);
    expect(ids.find(x=>x.value===p.id)).toMatchObject({available:true,label:"Demo"});
    expect(ids.find(x=>x.value==="missing:main")).toMatchObject({available:false});
    expect(providerChoices(undefined,[p.id]).find(x=>x.value===p.id)?.available).toBe(false);
    expect(providerChoices(undefined,[]).some(x=>x.value==="custom")).toBe(true);
  });
});
