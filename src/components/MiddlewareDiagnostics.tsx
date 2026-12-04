import { useState } from "react";
import { getTransport } from "../lib/transport";
import type { BuiltinPluginDescriptor } from "../lib/api/types";

type Diagnostic = {id?:number;count?:number;time:string;plugin:string;level?:string;kind?:string;phase?:string;outcome?:string;message:string;actions?:string[];duration_ms?:number|null};
const outcomes:Record<string,string>={selected:"已采用",ignored:"未采用",rejected:"已拒绝",failed:"失败",proposed:"提出动作",transformed:"已变换",unchanged:"无修改",committed:"已提交",duplicate:"跳过重复",overrode:"覆盖前项"};
const phases:Record<string,string>={before_output:"输出前失败",stream:"流式中断",account_failure:"账号失败结算",account_event:"账号事件",policy:"策略配置",onComplete:"完成",onStreamEvent:"流事件",onRequestHeaders:"请求头",onResponseHeaders:"响应头",response:"响应内容"};
const actions:Record<string,string>={retry:"重试",next_account:"换账号",return:"返回错误",continue:"续写","account.failure":"记录失败","account.update":"更新账号","account.success":"恢复账号","state.set":"保存插件状态","state.increment":"累加计数","request.replace":"修复请求"};
export function MiddlewareDiagnostics({catalog,installedIds}:{catalog:BuiltinPluginDescriptor[];installedIds:string[]}) {
  const [records,setRecords]=useState<Diagnostic[]>([]);
  const [busy,setBusy]=useState(false);
  const [loaded,setLoaded]=useState(false);
  const [error,setError]=useState("");
  const [scope,setScope]=useState("all");
  const [kind,setKind]=useState("execution");
  const visible=records.filter(row=>(kind==="all"||row.kind==="execution")&&(scope==="all"||installedIds.includes(row.plugin))).slice().reverse();
  return <details className="middleware-diagnostics">
    <summary>插件执行诊断</summary>
    <p>运行时全部账号共用最近 256 条记录；按已添加插件筛选并不代表仅当前账号。自动执行记录不包含请求正文或请求头值；高频无修改与流变换按同类汇总。</p>
    <div className="middleware-diagnostic-controls">
      <label>范围<select aria-label="诊断范围" value={scope} onChange={e=>setScope(e.target.value)}><option value="all">全部插件</option><option value="installed">当前列表中的插件</option></select></label>
      <label>类型<select aria-label="诊断类型" value={kind} onChange={e=>setKind(e.target.value)}><option value="execution">执行、决定与冲突</option><option value="all">包含插件原始日志</option></select></label>
      <button type="button" disabled={busy} onClick={async()=>{setBusy(true);setError("");try{const rows=await getTransport().call<Diagnostic[]>("plugin_middleware_diagnostics");setRecords(Array.isArray(rows)?rows:[]);setLoaded(true);}catch(e){setError(e instanceof Error?e.message:"无法读取插件诊断，请重试");}finally{setBusy(false);}}}>{busy?"读取中…":"刷新诊断"}</button>
    </div>
    {kind==="all"?<p>插件原始日志由脚本作者提供，可能包含其自行写入的内容。</p>:null}
    {error?<p role="alert">{error}</p>:null}
    {!loaded&&!error?<p>点击刷新查看实际执行记录。修改配置后，需要保存并发起请求才会产生新记录。</p>:null}
    {loaded&&!visible.length?<p>暂无符合筛选的记录</p>:null}
    <ol className="middleware-diagnostic-list" aria-label="插件诊断记录">
      {visible.map((row,index)=><li key={row.id ?? `${row.time}-${index}`}>
        <div><strong>{catalog.find(p=>p.id===row.plugin)?.name ?? row.plugin}</strong><span data-outcome={row.outcome}>{outcomes[row.outcome ?? ""] ?? row.level ?? "日志"}{row.count && row.count>1 ? ` ×${row.count}` : ""}</span></div>
        <small><time>{row.time}</time> · {phases[row.phase ?? ""] ?? row.phase ?? "插件日志"}{row.duration_ms!=null?` · ${row.duration_ms} ms`:""}</small>
        <p>{row.message}</p>
        {row.actions?.length?<span>{row.actions.map(a=>actions[a]??a).join("、")}</span>:null}
      </li>)}
    </ol>
  </details>;
}
