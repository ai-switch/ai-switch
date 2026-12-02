import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("../src/lib/transport", () => ({
  getTransport: () => ({ call: invoke, isDesktop: () => true }),
}));

import { desktopOnlyCommands } from "../src/lib/api/commandSupport";
import { getClientDirectTargets } from "../src/lib/api/client";

const target = {
  client_key: "codex",
  client_name: "Codex CLI",
  platform: "codex",
  restart_required: true,
};

describe("credential-aware direct mode", () => {
  beforeEach(() => invoke.mockReset());

  it("target discovery stays desktop-only", () => {
    expect(desktopOnlyCommands).toContain("get_client_direct_targets");
  });

  it("forwards the credential id and returns target metadata only", async () => {
    invoke.mockResolvedValueOnce([target]);
    const targets = await getClientDirectTargets("cred-1");
    expect(invoke).toHaveBeenCalledWith("get_client_direct_targets", { credentialId: "cred-1" });
    expect(targets).toEqual([target]);
    expect(JSON.stringify(targets)).not.toContain("token");
  });
});
