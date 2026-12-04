import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import { MiddlewareDiagnostics } from "../src/components/MiddlewareDiagnostics";
const { call }=vi.hoisted(()=>({call:vi.fn()}));
vi.mock("../src/lib/transport",()=>({getTransport:()=>({call})}));
beforeEach(()=>call.mockReset());
it("loads structured diagnostics on demand and distinguishes ignored actions",async()=>{
 call.mockResolvedValue([{id:1,time:"2026-11-28T12:00:00Z",plugin:"pack:one",kind:"execution",phase:"before_output",outcome:"ignored",message:"前面的插件已给出决定",actions:["retry"],duration_ms:4}]);
 render(<MiddlewareDiagnostics catalog={[]} installedIds={["pack:one"]}/>);
 expect(call).not.toHaveBeenCalled();
 await userEvent.click(screen.getByText("插件执行诊断"));
 await userEvent.click(screen.getByRole("button",{name:"刷新诊断"}));
 expect(await screen.findByText("未采用")).toBeInTheDocument();
 expect(screen.getByText("前面的插件已给出决定")).toBeInTheDocument();
 expect(call).toHaveBeenCalledWith("plugin_middleware_diagnostics");
 expect(screen.getByText(/运行时全部账号/)).toBeInTheDocument();
});
it("does not show arbitrary plugin log text unless logs are requested",async()=>{
 call.mockResolvedValue([{id:2,time:"now",plugin:"pack:other",kind:"log",level:"info",message:"developer text"}]);
 render(<MiddlewareDiagnostics catalog={[]} installedIds={[]}/>);
 await userEvent.click(screen.getByText("插件执行诊断"));await userEvent.click(screen.getByRole("button",{name:"刷新诊断"}));
 await screen.findByText("暂无符合筛选的记录");
 expect(screen.queryByText("developer text")).not.toBeInTheDocument();
 await userEvent.selectOptions(screen.getByLabelText("诊断类型"),"all");
 expect(screen.getByText("developer text")).toBeInTheDocument();
});
