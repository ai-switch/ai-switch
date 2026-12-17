import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { PluginsScreen } from "../src/screens/PluginsScreen";
import { createQueryClient } from "../src/lib/query/queryClient";
import { I18nProvider } from "../src/lib/i18n";
import * as api from "../src/lib/api/client";
import { openExternal } from "../src/lib/openExternal";
import type { BuiltinPluginDescriptor, PluginAccountUsage, PluginSummary } from "../src/lib/api/types";
import builtinManifest from "../src-tauri/src/services/builtin_plugins/scripts/manifest.json";

vi.mock("../src/lib/openExternal", () => ({ openExternal: vi.fn() }));
vi.mock("../src/lib/api/client", () => ({
  listBuiltinPlugins: vi.fn(), pluginAccountUsage: vi.fn(), setBuiltinAccountPlugin: vi.fn(),
  accountProviderCatalog: vi.fn(), pluginPackList: vi.fn(), pluginPackGetDetail: vi.fn(),
  readPluginRegistry: vi.fn(), pluginPackInstallFolder: vi.fn(), pluginPackInstallUrl: vi.fn(),
  pluginPackSetEnabled: vi.fn(), pluginPackUninstall: vi.fn(),
}));

const compression = "builtin.request.compression";
const retry = "builtin.recovery.retry";
const account: PluginAccountUsage = {
  id: "a", name: "账号 A", provider: "custom", enabled: [retry, "pack:example-relay", "pack:example-relay"],
  disabled: [compression], bypassed: [], editable: true, revision: "first",
};
const pack: PluginSummary = { id:"example-relay", name:"Example Relay", description:"Demo", author:"tester", license:"MIT",
  enabled:true, source:"local", has_middleware:true, preset_count:0, warnings:[], version:"1.1.0", schema_version:2 };

function show(onOpenProvider?: (provider: string) => void) {
  const client = createQueryClient();
  client.setDefaultOptions({queries:{retry:false,staleTime:10000}});
  render(<QueryClientProvider client={client}><I18nProvider initialLanguage="zh-CN"><PluginsScreen onOpenProvider={onOpenProvider}/></I18nProvider></QueryClientProvider>);
  return {client};
}

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  vi.mocked(api.listBuiltinPlugins).mockResolvedValue(builtinManifest as BuiltinPluginDescriptor[]);
  vi.mocked(api.pluginPackList).mockResolvedValue([pack]);
  vi.mocked(api.pluginPackGetDetail).mockResolvedValue({manifest:{...pack, schema_version:2, contributes:{provider_presets:[]}}, enabled:true, source:"local", path:"/test"});
  vi.mocked(api.accountProviderCatalog).mockResolvedValue({revision:"cat",stored_ids:[],warnings:[],providers:[{
    id:"example-relay:main", label:"Example", kind:"api", pack_id:pack.id, available:true, template_version:1,
    hosts:[{hostname:"relay.example.test",include_subdomains:false}], presets:[],
    features:[
      {id:"wallet",kind:"balance",drivers:["sub2api"],enabled_by_default:false},
      {id:"discover",kind:"models",enabled_by_default:false,handler:"list",
        requests:[{id:"list",method:"GET",origin:"https://models.example.test",path:"/models",auth:"none",params:{},response_fields:["data[].id"]}]},
    ],
  }]});
  vi.mocked(api.pluginAccountUsage).mockResolvedValue([account, {...account,id:"b",name:"账号 B",provider:"custom",enabled:[retry],disabled:[],bypassed:["request"]}]);
});

it("searches the installed packs and builtin features without requesting a community index", async () => {
  show();
  const search = screen.getByRole("searchbox", {name:"搜索插件"});
  expect(await screen.findByText("请求体压缩")).toBeVisible();
  fireEvent.change(search, {target:{value:"codec.BROTLI"}});
  expect(screen.getByText("请求体压缩")).toBeVisible();
  expect(screen.queryByText("图片处理")).not.toBeInTheDocument();
  for (const value of ["example-relay", "demo", "tester"]) {
    fireEvent.change(search, {target:{value}});
    expect(screen.getByText(pack.name)).toBeVisible();
  }
  fireEvent.change(search, {target:{value:"unknown.entry"}});
  expect(screen.getByText("没有匹配的插件")).toBeVisible();
  expect(api.readPluginRegistry).not.toHaveBeenCalled();
  expect(api.pluginPackSetEnabled).not.toHaveBeenCalled();
});

it("enables only an explicitly selected account and respects passthrough lanes", async () => {
  const updated = {...account, enabled:[...account.enabled,compression], disabled:[], revision:"second"};
  vi.mocked(api.setBuiltinAccountPlugin).mockResolvedValue(updated);
  const {client} = show();
  await userEvent.click(await screen.findByRole("button", {name:"管理 请求体压缩"}));
  const panel = within(screen.getByRole("region", {name:"请求体压缩 · 账号设置"}));
  expect(panel.getByRole("switch", {name:"账号 B"})).toBeDisabled();
  expect(panel.getByText(/已透传/)).toBeInTheDocument();
  await userEvent.click(panel.getByRole("switch", {name:"账号 A"}));
  await waitFor(() => expect(panel.getByRole("switch",{name:"账号 A"})).toBeChecked());
  expect(api.setBuiltinAccountPlugin).toHaveBeenCalledTimes(1);
  expect(api.setBuiltinAccountPlugin).toHaveBeenCalledWith({id:"a",plugin_id:compression,enabled:true,revision:"first"});
  expect(client.getQueryData<PluginAccountUsage[]>(["plugin-account-usage"])?.[0]).toEqual(updated);
  expect(api.pluginPackSetEnabled).not.toHaveBeenCalled();
});

it("does not report success on a stale account and refreshes without retrying the write", async () => {
  vi.mocked(api.setBuiltinAccountPlugin).mockRejectedValue({code:"plugin.account_stale"});
  show();
  await userEvent.click(await screen.findByRole("button", {name:"管理 请求体压缩"}));
  await userEvent.click(screen.getByRole("switch", {name:"账号 A"}));
  expect(await screen.findByRole("alert")).toHaveTextContent(/已变化/);
  await waitFor(() => expect(api.pluginAccountUsage).toHaveBeenCalledTimes(2));
  expect(api.setBuiltinAccountPlugin).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("switch", {name:"账号 A"})).not.toBeChecked();
});

it("ranks by distinct locally configured accounts, not duplicate pipeline references", async () => {
  show();
  await userEvent.click(screen.getByRole("button", {name:"排行榜"}));
  const list = within(await screen.findByRole("list",{name:"本机排行"}));
  const results = list.getAllByRole("listitem");
  expect(results).toHaveLength(2);
  expect(results[0]).toHaveTextContent("失败重试");
  expect(results[0]).toHaveTextContent("2 个账号");
  expect(results[1]).toHaveTextContent("Example Relay");
  expect(results[1]).toHaveTextContent("1 个账号");
});

it("discovers shipped samples offline, loads a chosen repository, and separates download metrics", async () => {
  const base = {version:"1.0.0",description:"Relay integration",tags:["sub2api"],repository:"someone/relay"};
  vi.mocked(api.readPluginRegistry).mockResolvedValue({schema_version:1,generated_at:"2026-12-13T00:00:00Z",plugins:[
    {...base,id:"old",name:"Old",downloads:2200,downloads_7d:4},
    {...base,id:"trending",name:"Trending",downloads:110,downloads_7d:90},
    {...base,id:"none",name:"No stats",downloads:null,downloads_7d:null},
  ]});
  show();
  await userEvent.click(screen.getByRole("button", {name:"发现"}));
  expect(await screen.findByText("响应内容转换示例")).toBeVisible();
  expect(api.readPluginRegistry).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("GitHub 目录仓库"),{target:{value:"org/community"}});
  await userEvent.click(screen.getByRole("button",{name:"加载目录"}));
  expect(await screen.findByText("Trending")).toBeVisible();
  expect(api.readPluginRegistry).toHaveBeenCalledWith("org/community");
  await userEvent.click(screen.getByRole("button", {name:"排行榜"}));
  await userEvent.click(screen.getByRole("button", {name:"近 7 天下载"}));
  const ranked = () => within(screen.getByRole("list", {name:"社区下载排行"})).getAllByRole("listitem");
  expect(ranked()).toHaveLength(2);
  expect(ranked()[0]).toHaveTextContent("Trending");
  await userEvent.click(screen.getByRole("button", {name:"累计下载"}));
  expect(ranked()[0]).toHaveTextContent("Old");
  await userEvent.click(within(ranked()[0]).getByRole("button", {name:"查看项目 Old"}));
  expect(openExternal).toHaveBeenCalledWith("https://github.com/someone/relay");
  expect(api.pluginPackInstallUrl).not.toHaveBeenCalled();
  expect(api.pluginPackSetEnabled).not.toHaveBeenCalled();
});

it("keeps local plugins and the existing installer usable when the registry is unavailable", async () => {
  vi.mocked(api.readPluginRegistry).mockRejectedValue(new Error("offline"));
  show();
  await userEvent.click(screen.getByRole("button", {name:"发现"}));
  fireEvent.change(screen.getByLabelText("GitHub 目录仓库"),{target:{value:"org/community"}});
  await userEvent.click(screen.getByRole("button",{name:"加载目录"}));
  expect(await screen.findByRole("alert")).toHaveTextContent(/无法读取/);
  expect(screen.getByText("响应内容转换示例")).toBeVisible();
  await userEvent.click(screen.getByRole("button", {name:"安装与管理"}));
  expect(await screen.findByRole("button",{name:"从文件夹安装"})).toBeVisible();
  expect(screen.getByRole("checkbox", {name:"已启用 Example Relay"})).toBeChecked();
  expect(screen.queryByText(/不会加载或执行任何代码/)).not.toBeInTheDocument();
});

it("opens the selected pack in the installer and counts disabled references too", async () => {
  vi.mocked(api.accountProviderCatalog).mockResolvedValue({revision:"cat",stored_ids:[],warnings:[],providers:[{
    id:"example-relay:main", label:"Example", kind:"api", pack_id:pack.id, available:true, template_version:1,
    hosts:[{hostname:"relay.example.test",include_subdomains:false}], presets:[],
    features:[
      {id:"wallet",kind:"balance",drivers:["sub2api"],enabled_by_default:false},
      {id:"discover",kind:"models",enabled_by_default:false,handler:"list",
        requests:[{id:"list",method:"GET",origin:"https://models.example.test",path:"/models",auth:"none",params:{},response_fields:["data[].id"]}]},
    ],
  }]});
  vi.mocked(api.pluginAccountUsage).mockResolvedValue([account, { ...account, id: "c", name: "third", enabled: [], disabled: ["pack:example-relay"] }]);
  vi.mocked(api.pluginPackList).mockResolvedValue([{ ...pack, id: "first", name: "First" }, pack]);
  show();
  await userEvent.click(await screen.findByRole("button", { name: "管理 Example Relay" }));
  expect(await screen.findByText("已有 2 个账号引用")).toBeVisible();
  expect(api.pluginPackGetDetail).toHaveBeenCalledWith("example-relay");
});

it("opens the existing supplier filter from a local account when the catalog only contains plugin providers", async () => {
  const open = vi.fn();
  show(open);
  await userEvent.click(await screen.findByRole("button", { name: "管理 请求体压缩" }));
  await userEvent.click(screen.getByRole("button", { name: "查看 自定义API 的账号" }));
  expect(open).toHaveBeenCalledWith("custom");
});

it("searches names, domain, capabilities, and drivers without requesting a community index", async () => {
  const onOpenProvider = vi.fn();
  show(onOpenProvider);
  const search = screen.getByRole("searchbox", {name:"搜索插件"});
  expect(await screen.findByText("请求体压缩")).toBeVisible();
  fireEvent.change(search, {target:{value:"codec.BROTLI"}});
  expect(screen.getByText("请求体压缩")).toBeVisible();
  expect(screen.queryByText("图片处理")).not.toBeInTheDocument();
  for (const value of ["relay.example.test", "sub2api", "tester", "models.example.test discover"]) {
    fireEvent.change(search, {target:{value}});
    expect(screen.getByText(pack.name)).toBeVisible();
  }
  await userEvent.click(screen.getByRole("button", {name:"查看 Example 的账号"}));
  expect(onOpenProvider).toHaveBeenCalledWith("example-relay:main");
  fireEvent.change(search, {target:{value:"unknown.entry"}});
  expect(screen.getByText("没有匹配的插件")).toBeVisible();
  expect(api.readPluginRegistry).not.toHaveBeenCalled();
  expect(api.pluginPackSetEnabled).not.toHaveBeenCalled();
});

it("counts a provider-only reference without requiring a pipeline entry", async () => {
  vi.mocked(api.pluginAccountUsage).mockResolvedValue([{...account,provider:"example-relay:main",enabled:[],disabled:[]}]);
  show();
  await userEvent.click(await screen.findByRole("button", { name: "管理 Example Relay" }));
  expect(await screen.findByText("已有 1 个账号引用")).toBeVisible();
});
