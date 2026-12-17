import { I18nProvider } from "../src/lib/i18n";
import { act, fireEvent, render as renderReact, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { ProviderTasks } from "../src/components/accounts/ProviderTasks";
import * as api from "../src/lib/api/client";
import type { ProviderTaskResult, RegisteredProvider } from "../src/lib/api/types";

vi.mock("../src/lib/api/client", () => ({ accountProviderConsent: vi.fn(), grantAccountProviderFeature: vi.fn(),
  revokeAccountProviderFeature: vi.fn(), runAccountProviderFeature: vi.fn(), cancelAccountProviderFeature: vi.fn() }));
const requests = [{ id: "read", method: "POST", origin: "https://relay.example.test", path: "/claim", auth: "api_key", params: {}, response_fields: ["ok"] }] as const;
const props = (kind: "models" | "usage" | "action", saved=true) => ({
  accountId: "A", name: "Alpha", provider: { id:"demo:main",label:"Relay",pack_id:"demo",available:true,hosts:[],kind:"api",presets:[],template_version:1,
    features:[{kind,id:"task",label:"测试功能",enabled_by_default:false,handler:"go",requests}] } as unknown as RegisteredProvider,
  config: saved ? { provider_options: { version:1,features:{task:{enabled:true}} } } : {},
  changes:{}, onChange:vi.fn(), onModels:vi.fn(), onBalance:vi.fn(), dirty:false,
});
const consent = {feature_id:"demo:main:task",kind:"action", granted:true, requests, revision:"reviewed",origins:[requests[0].origin]};
beforeEach(()=>{
  vi.resetAllMocks();
  vi.mocked(api.cancelAccountProviderFeature).mockResolvedValue(true);
  vi.spyOn(window,"confirm").mockReturnValue(true);
  vi.mocked(api.accountProviderConsent).mockResolvedValue(structuredClone(consent) as unknown as apiConsent);
});
type apiConsent=Awaited<ReturnType<typeof api.accountProviderConsent>>;
it("account_actions_off_by_default and authorization does not execute an action",async()=>{
  const p=props("action",false);
  const view=render(<ProviderTasks {...p}/>);
  const toggle=screen.getByRole("switch",{name:"启用 测试功能"});
  expect(toggle).not.toBeChecked(); fireEvent.click(toggle);
  expect(p.onChange).toHaveBeenCalledWith("task",true);
  expect(api.accountProviderConsent).not.toHaveBeenCalled();
  vi.mocked(api.accountProviderConsent).mockResolvedValueOnce({...consent,granted:false} as unknown as apiConsent);
  view.rerender(<ProviderTasks {...props("action")}/>);
  fireEvent.click(await screen.findByRole("button",{name:"授权此账号"}));
  expect(window.confirm).toHaveBeenCalledWith(expect.stringMatching(/Alpha[\s\S]*POST https:\/\/relay.example.test\/claim[\s\S]*费用/));
  expect(api.grantAccountProviderFeature).toHaveBeenCalledWith("A","task","reviewed");
  fireEvent.click(await screen.findByRole("button",{name:"撤销授权"}));
  expect(api.revokeAccountProviderFeature).toHaveBeenCalledWith("A","task");
  expect(api.runAccountProviderFeature).not.toHaveBeenCalled();
});
it("cancels by request ID and never retries an uncertain action",async()=>{
  let finish!:(value:ProviderTaskResult)=>void;
  vi.mocked(api.runAccountProviderFeature).mockImplementation(()=>new Promise(resolve=>{finish=resolve;}));
  render(<ProviderTasks {...props("action")}/>);
  fireEvent.click(await screen.findByRole("button",{name:"执行操作"}));
  const id=vi.mocked(api.runAccountProviderFeature).mock.calls[0][0].request_id;
  fireEvent.click(screen.getByRole("button",{name:"取消任务"}));
  expect(api.cancelAccountProviderFeature).toHaveBeenCalledWith(id);
  await act(async()=>finish({request_id:id,status:"unknown",error_code:"provider.timeout"}));
  expect(await screen.findByText(/结果待确认/)).toBeVisible();
  expect(api.runAccountProviderFeature).toHaveBeenCalledOnce();
});
it("previews models before adoption, ignores late replies after switching accounts",async()=>{
  const p=props("models");
  let finish!:(value:ProviderTaskResult)=>void;
  vi.mocked(api.runAccountProviderFeature).mockImplementation(({request_id})=>new Promise(resolve=>{finish=r=>resolve({...r,request_id});}));
  const view=render(<ProviderTasks {...p}/>);
  fireEvent.click(await screen.findByRole("button",{name:"获取模型"}));
  const result:ProviderTaskResult={request_id:"id", status:"completed",result:{kind:"models",value:[{id:"model-a"},{id:"model-b"}]}};
  await act(async()=>finish(result));
  expect(p.onModels).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("checkbox",{name:"model-b"}));
  fireEvent.click(screen.getByRole("button",{name:"采用所选模型"}));
  expect(p.onModels).toHaveBeenCalledWith([{id:"model-a"}]);
  fireEvent.click(screen.getByRole("button",{name:"获取模型"}));
  view.rerender(<ProviderTasks {...p} accountId="B" name="Beta"/>);
  await act(async()=>finish(result));
  expect(screen.queryByText("model-a")).toBeNull();
  expect(p.onModels).toHaveBeenCalledOnce();
});
it("shows usage separately without touching a balance",async()=>{
  const p=props("usage");
  vi.mocked(api.runAccountProviderFeature).mockImplementation(async({request_id})=>({request_id,status:"completed" as const,result:{kind:"usage" as const,value:{metric:"billing" as const,value:4,unit:"USD",scope:"account" as const,start:"2026-01-01T00:00:00Z",end:"2026-02-01T00:00:00Z"}}}));
  render(<ProviderTasks {...p}/>);
  fireEvent.click(await screen.findByRole("button",{name:"查询用量"}));
  await waitFor(()=>expect(screen.getByText(/billing.*4 USD.*account/)).toBeVisible());
  expect(p.onBalance).not.toHaveBeenCalled();
});

// Standalone defaults to English outside its host. Run these OT scenarios in their declared locale.
function render(ui: React.ReactElement) {
  return renderReact(ui, { wrapper: ({ children }) => <I18nProvider initialLanguage="zh-CN">{children}</I18nProvider> });
}
