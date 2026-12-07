import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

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

  it("shows distinct states and buttons", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "get_pii_model_status") {
        return {
          installed: false,
          runtime_available: false,
          download: "idle",
          message: "PII 模型未安装",
        };
      }
      return undefined;
    });
    render(<PiiModelSettings />);
    expect(await screen.findByText("PII 模型未安装")).toBeTruthy();
    for (const label of ["下载模型", "取消下载", "预热", "删除模型"]) {
      expect(screen.getByRole("button", { name: label })).toBeTruthy();
    }
    fireEvent.click(screen.getByRole("button", { name: "下载模型" }));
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
  fireEvent.click(screen.getByRole("checkbox", {name:"启用本地 PII 模型识别"}));
  await waitFor(()=>expect(persisted.pii_model_enabled).toBe(true));
  expect(persisted.language).toBe("en");
});
