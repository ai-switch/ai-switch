import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { settingsFixture } from "../src/test/fixtures";
import { PiiModelSettings } from "../src/components/settings/PiiModelSettings";
import {
  getPiiModelStatus,
  startPiiModelDownload,
  warmPiiModel,
} from "../src/lib/api/client";

describe("PII model settings", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("reports an unavailable runtime without inventing a model", async () => {
    invoke.mockResolvedValue({
      installed: false,
      runtime_available: false,
      download: "idle",
      message: "PII 模型未安装；可在设置中显式下载",
    });
    const status = await getPiiModelStatus();
    expect(status.installed).toBe(false);
    expect(invoke).toHaveBeenCalledWith("get_pii_model_status", undefined);
  });

  it("keeps download and warm explicit", async () => {
    invoke.mockResolvedValue(undefined);
    await startPiiModelDownload("https://mirror.example");
    expect(invoke).toHaveBeenCalledWith("start_pii_model_download", {
      mirror: "https://mirror.example",
    });
    invoke.mockResolvedValue({
      installed: false,
      runtime_available: false,
      download: "idle",
      message: "unavailable",
    });
    await warmPiiModel();
    expect(invoke).toHaveBeenCalledWith("warm_pii_model", undefined);
  });

  it("shows verified file and runtime status separately and only enables valid actions", async () => {
    invoke.mockResolvedValue({ supported: true, installed: true, runtime_available: true,
      file_state: "ready", runtime_state: "ready", device: "CPU", load_ms: 87,
      downloaded_bytes: 2097152, total_bytes: 2097152, download: "ready", message: "已就绪" });
    render(<PiiModelSettings />);
    expect(await screen.findByText(/当前平台可下载/)).toBeInTheDocument();
    expect(screen.getByText(/文件状态：ready/)).toBeInTheDocument();
    expect(screen.getByText(/运行状态：ready（CPU）/)).toBeInTheDocument();
    expect(screen.getByText(/2.0 MB \/ 2.0 MB/)).toBeInTheDocument();
    expect(screen.getByText(/87 ms/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重新校验/补齐" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "立即加载" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "取消下载" })).toBeDisabled();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("blocks unsupported downloads and warm/delete before verified files exist", async () => {
    invoke.mockResolvedValue({ supported: false, file_state: "missing", runtime_state: "stopped",
      installed: false, runtime_available: false, download: "idle", message: "未安装" });
    render(<PiiModelSettings />);
    expect(await screen.findByText(/当前平台不支持/)).toBeInTheDocument();
    for (const name of ["下载模型与运行时", "取消下载", "立即加载", "删除本地文件"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
  });

  it("resumes the progress view when mounted during a download and allows cancellation only", async () => {
    invoke.mockResolvedValue({ supported: true, file_state: "partial", runtime_state: "stopped",
      installed: false, runtime_available: false, download: {downloading:{bytes:1024, total:4096}}, message: "下载中" });
    render(<PiiModelSettings />);
    expect(await screen.findByText(/下载进度：下载中 25%/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "下载中…" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "删除本地文件" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "取消下载" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cancel_pii_model_download", undefined));
  });

  it("does not leak raw download errors and recovers after retrying status", async () => {
    invoke.mockRejectedValueOnce(new Error("private-url")).mockResolvedValue({
      supported: true, installed: false, runtime_available: false, file_state: "missing",
      runtime_state: "stopped", download: {failed: "private-download-url"}, message: "未安装",
    });
    render(<PiiModelSettings />);
    fireEvent.click(await screen.findByRole("button", {name:"重试读取模型状态"}));
    expect(await screen.findByText(/下载失败/)).toBeInTheDocument();
    expect(screen.queryByText(/private-/)).not.toBeInTheDocument();
  });

  it("validates the mirror before downloading and uses the trimmed draft without saving it", async () => {
    const save = vi.fn();
    invoke.mockResolvedValue({ supported: true, file_state: "missing", download: "idle", message: "未安装" });
    render(<PiiModelSettings settings={settingsFixture} onSave={save} />);
    await screen.findByText("未安装");
    const mirror = screen.getByRole("textbox", { name: "下载镜像地址" });
    const button = screen.getByRole("button", { name: "下载模型与运行时" });
    for (const value of ["ftp://host", "https://user@host", "https://host/?token=x", "https://host/#x"]) {
      fireEvent.change(mirror, { target: { value } });
      fireEvent.click(button);
      expect(screen.getByRole("alert")).toHaveTextContent("不含凭据");
    }
    expect(invoke).toHaveBeenCalledTimes(1);
    fireEvent.change(mirror, { target: { value: "  https://mirror.example/models/  " } });
    fireEvent.click(button);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("start_pii_model_download", { mirror: "https://mirror.example/models/" }));
    expect(save).not.toHaveBeenCalled();
  });

  it("does not turn a cancelled blocking download into an error when its promise rejects", async () => {
    let rejectDownload!: (error: Error) => void;
    invoke.mockImplementation(async (command) => {
      if (command === "start_pii_model_download") return new Promise((_, reject) => { rejectDownload = reject; });
      if (command === "cancel_pii_model_download") return;
      return { supported: true, file_state: "missing", download: "idle", message: "未安装" };
    });
    render(<PiiModelSettings />);
    await screen.findByText("未安装");
    fireEvent.click(screen.getByRole("button", { name: "下载模型与运行时" }));
    fireEvent.click(screen.getByRole("button", { name: "取消下载" }));
    await screen.findByText(/已请求取消/);
    rejectDownload(new Error("transport-private"));
    await waitFor(() => expect(screen.getByRole("button", { name: "下载模型与运行时" })).toBeEnabled());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText(/已请求取消/)).toBeInTheDocument();
  });

  it("never shows internal paths on a degraded runtime or failed file operations", async () => {
    invoke.mockImplementation(async (command) => {
      if (command !== "get_pii_model_status") throw new Error("private-path");
      return { supported: true, file_state: "ready", runtime_state: "degraded", download: "ready",
        message: "private-path", last_error: "private-path" };
    });
    render(<PiiModelSettings />);
    await screen.findByText(/运行状态：degraded/);
    expect(screen.queryByText(/private-path/)).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "立即加载" }));
    await screen.findByText(/模型加载失败/);
    fireEvent.click(screen.getByRole("button", { name: "删除本地文件" }));
    await screen.findByText(/删除失败/);
    expect(screen.queryByText(/private-path/)).not.toBeInTheDocument();
  });

  it("shows distinct states and buttons", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_pii_model_status") {
        return {
          supported: true, file_state: "missing", installed: false,
          runtime_available: false,
          download: "idle",
          message: "PII 模型未安装",
        };
      }
      return undefined;
    });
    render(<PiiModelSettings />);
    expect(await screen.findByText("PII 模型未安装")).toBeTruthy();
    for (const label of ["下载模型与运行时", "取消下载", "立即加载", "删除本地文件"]) {
      expect(screen.getByRole("button", { name: label })).toBeTruthy();
    }
    fireEvent.click(screen.getByRole("button", { name: "下载模型与运行时" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("start_pii_model_download", { mirror: null }),
    );
  });
});

it("PII card saves only its fields instead of overwriting a newer language preference", async () => {
  invoke.mockResolvedValue({ installed:false, runtime_available:false, download:"idle", message:"未安装" });
  const stale = {language:"zh-CN",pii_model_enabled:false} as import("../src/lib/api/types").AppSettings;
  let persisted = {...stale, language:"en"};
  render(<PiiModelSettings settings={stale} onSave={async patch=>{persisted={...persisted,...patch};}}/>);
  fireEvent.click(screen.getByRole("checkbox", {name:"启用本地 PII 模型"}));
  await waitFor(()=>expect(persisted.pii_model_enabled).toBe(true));
  expect(persisted.language).toBe("en");
});
