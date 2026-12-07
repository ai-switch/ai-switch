import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useTrafficActivity } from "../../src/lib/useTrafficActivity";
import { releaseSubscription } from "../../src/lib/transport/releaseSubscription";
const {subscribe}=vi.hoisted(()=>({subscribe:vi.fn()}));
vi.mock("../../src/lib/transport",()=>({getTransport:()=>({subscribe})}));
vi.mock("../../src/lib/api/client",()=>({getRouteProxyActiveAttempts:async()=>({epoch:"runtime",sequence:0,active:[]})}));
beforeEach(()=>vi.clearAllMocks());afterEach(()=>vi.restoreAllMocks());
describe("async subscription cleanup",()=>{
 it("calls release immediately, returns void and reports rejected cleanup",async()=>{const error=new Error("release failed");const report=vi.fn();let called=false;const result=releaseSubscription(()=>{called=true;return Promise.reject(error);},report);expect(called).toBe(true);expect(result).toBeUndefined();await waitFor(()=>expect(report).toHaveBeenCalledWith(error));});
 it("keeps hook unmount safe when a synchronous release throws",async()=>{const error=new Error("bridge closed");const report=vi.spyOn(console,"error").mockImplementation(()=>{});subscribe.mockResolvedValue(()=>{throw error;});const {result,unmount}=renderHook(()=>useTrafficActivity());await waitFor(()=>expect(result.current.snapshot?.epoch).toBe("runtime"));expect(()=>unmount()).not.toThrow();expect(report).toHaveBeenCalledWith("Subscription cleanup failed",error);});
 it("contains async release rejection after the real hook unmounts",async()=>{const error=new Error("late release failed");const report=vi.spyOn(console,"error").mockImplementation(()=>{});subscribe.mockResolvedValue(()=>Promise.reject(error));const {result,unmount}=renderHook(()=>useTrafficActivity());await waitFor(()=>expect(result.current.snapshot).not.toBeNull());unmount();await waitFor(()=>expect(report).toHaveBeenCalledWith("Subscription cleanup failed",error));});
 it("cleans up an attach that resolves after unmount exactly once",async()=>{let resolve!:(release:()=>Promise<void>)=>void;subscribe.mockImplementation(()=>new Promise(done=>{resolve=done;}));const {unmount}=renderHook(()=>useTrafficActivity());unmount();const release=vi.fn(async()=>{});await act(async()=>resolve(release));expect(release).toHaveBeenCalledOnce();});
});
