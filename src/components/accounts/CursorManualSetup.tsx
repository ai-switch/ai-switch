import { useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { fetchRouteProxyModels } from "../../lib/routeProxyModels";
import { AgentLogo } from "../brand/AgentLogo";
import { EndpointRow } from "./EndpointRow";

type CursorManualSetupProps = {
  httpEndpoint: string | null;
  httpsEndpoint: string | null;
  baseKey: string | null;
};

export function CursorManualSetup({ httpEndpoint, httpsEndpoint, baseKey }: CursorManualSetupProps) {
  const titleId = useId();
  const modelId = useId();
  const [model, setModel] = useState("");
  const { data } = useQuery({
    queryKey: ["all-route-proxy-models", "codex"],
    queryFn: () => fetchRouteProxyModels("codex"),
  });
  const models = data?.map(({ id }) => id) ?? [];

  return (
    <section aria-labelledby={titleId} className="mt-3 rounded-xl border border-stone-200 bg-white px-4 py-3">
      <div className="flex items-start gap-2">
        <AgentLogo clientKey="cursor" className="h-6 w-6" />
        <div>
          <h2 className="text-[12px] font-semibold text-stone-800" id={titleId}>Cursor IDE（手动配置）</h2>
          <p className="mt-1 text-[11px] leading-5 text-stone-500">
            在 Cursor 的 Settings &gt; Models 中手动填写 OpenAI-compatible 参数。不会写入 Cursor 的本地设置，也不会把复制参数标记为已配置。
          </p>
        </div>
      </div>
      <div className="mt-3 grid gap-2.5">
        <EndpointRow label="Cursor Base URL" value={httpEndpoint} />
        {httpsEndpoint ? <EndpointRow label="Cursor HTTPS Base URL" value={httpsEndpoint} /> : null}
        <EndpointRow label="Cursor API Key" secret value={baseKey ? `${baseKey}.cursor` : null} />
        <label className="grid gap-1 text-[11px] font-semibold text-stone-600" htmlFor={modelId}>
          Cursor 模型（手动选择）
          <select
            aria-label="Cursor 模型"
            className="h-8 rounded-md border border-stone-200 bg-white px-2.5 font-mono text-[11px] font-normal text-stone-800 outline-none focus:border-blue-400"
            id={modelId}
            onChange={(event) => setModel(event.target.value)}
            value={models.includes(model) ? model : models[0] ?? ""}
          >
            {models.length > 0 ? models.map((id) => <option key={id} value={id}>{id}</option>) : (
              <option value="">网关暂未返回可选模型</option>
            )}
          </select>
        </label>
        <p className="text-[11px] leading-5 text-stone-500">
          远程 Cursor 或非本机运行环境无法访问 127.0.0.1；HTTPS 连接需要在客户端信任本地根证书。模型选择仅供手动填写，不会修改 Cursor 设置。
        </p>
      </div>
    </section>
  );
}
