import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { GeminiClientsPanel } from "../src/components/accounts/GeminiClientsPanel";

describe("Gemini client setup", () => {
  it("shows copyable BYOK fields without claiming automatic configuration", () => {
    render(
      <GeminiClientsPanel
        clientTagKey=""
        gatewayUrl="http://127.0.0.1:43111/v1beta"
        model="gemini-flash"
        onWrite={vi.fn(async () => {})}
      />,
    );
    expect(screen.getByText("http://127.0.0.1:43111/v1beta")).toBeTruthy();
    expect(screen.getByText(/Cursor IDE 为手动 BYOK/)).toBeTruthy();
    expect(screen.getByText(/由网关按客户端自动注入/)).toBeTruthy();
    expect(screen.queryByText("sk-fixture")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "复制网关地址" }));
    expect(screen.getByText(/已复制网关地址/)).toBeTruthy();
  });
});
