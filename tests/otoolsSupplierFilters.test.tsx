import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { SupplierFilterSelect } from "../src/components/accounts/SupplierFilterSelect";
import { clearInvalidFilters, filterAccounts } from "../src/lib/supplierFilters";
import type { FilterableAccount, SupplierFilterState } from "../src/lib/supplierFilters";

const accounts: FilterableAccount[] = [
  { id: "1", vendor: "claude", source: "official", model: "m1", slot: "s1" },
  { id: "2", vendor: "claude", source: "relay", model: "m2", slot: "s2" },
  { id: "3", vendor: "codex", source: "official", model: "m1", slot: "s1" },
];

const filters: SupplierFilterState = { vendor: "claude", source: "official", model: "m1", slot: "s1" };

describe("supplier filters", () => {
  it("filters_compose_vendor_source_model_and_slot", () => {
    expect(filterAccounts(accounts, filters).map((account) => account.id)).toEqual(["1"]);
    expect(filterAccounts(accounts, { ...filters, source: "relay" })).toEqual([]);
  });

  it("clearing_or_removing_vendor_keeps_valid_selection", () => {
    expect(filterAccounts(accounts, { ...filters, vendor: "" }).map((account) => account.id)).toEqual(["1", "3"]);
    const withoutVendor = accounts.filter((account) => account.vendor !== "claude");
    const cleared = clearInvalidFilters(withoutVendor, filters);
    expect(cleared.vendor).toBe("");
    expect(cleared.model).toBe("m1");
    expect(cleared.slot).toBe("s1");
    expect(filterAccounts(withoutVendor, cleared).map((account) => account.id)).toEqual(["3"]);
  });

  it("filter_menu_keyboard_dismiss_and_focus_return", async () => {
    const onChange = vi.fn();
    render(
      <SupplierFilterSelect
        ariaLabel="供应商筛选"
        label="供应商"
        onChange={onChange}
        options={[{ value: "claude", label: "Claude" }, { value: "codex", label: "Codex" }]}
        value=""
      />,
    );
    const trigger = screen.getByRole("button", { name: "供应商筛选" });
    fireEvent.click(trigger);
    const panel = await screen.findByRole("listbox");
    const option = screen.getByRole("option", { name: "Claude" });
    fireEvent.click(option);
    await waitFor(() => expect(onChange).toHaveBeenCalledWith("claude"));
    expect(panel).toBeTruthy();

    fireEvent.click(trigger);
    const openPanel = await screen.findByRole("listbox");
    fireEvent.keyDown(openPanel, { key: "Escape" });
    await waitFor(() => expect(document.activeElement).toBe(trigger));
  });

  it("account_model_hover_does_not_block_actions", () => {
    render(
      <SupplierFilterSelect
        ariaLabel="模型筛选"
        label="模型"
        onChange={() => {}}
        options={[{ value: "m1", label: "m1" }]}
        value=""
      />,
    );
    const button = screen.getByRole("button", { name: "模型筛选" });
    fireEvent.mouseOver(button);
    fireEvent.click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
  });
});
