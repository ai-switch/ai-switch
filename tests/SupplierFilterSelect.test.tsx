import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SupplierFilterMenu } from "../src/components/accounts/SupplierFilterMenu";
import { SupplierFilterSelect } from "../src/components/accounts/SupplierFilterSelect";

const options = [
  { value: "all", label: "All providers" },
  { value: "openai", label: "OpenAI" },
  { value: "claude", label: "Claude" },
];

function Filter({ onChange = vi.fn(), ariaLabel = "Provider" }) {
  const [value, setValue] = useState("all");
  return <SupplierFilterSelect ariaLabel={ariaLabel} label="Provider" options={options} value={value}
    onChange={(next) => { setValue(next); onChange(next); }} />;
}

afterEach(() => vi.restoreAllMocks());

describe("SupplierFilterSelect custom option panel", () => {
  it("keeps the existing display while making the hit target an accessible combobox", () => {
    render(<Filter />);
    const trigger = screen.getByRole("combobox", { name: "Provider" });
    expect(trigger.tagName).toBe("BUTTON");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(trigger.parentElement).toHaveClass("h-8", "bg-stone-50", "rounded-lg");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });

  it("opens a portalled panel with the current option selected", async () => {
    const { container } = render(<Filter />);
    await userEvent.click(screen.getByRole("combobox", { name: "Provider" }));
    const panel = screen.getByRole("listbox", { name: "Provider" });
    expect(container).not.toContainElement(panel);
    expect(panel).toHaveAttribute("data-supplier-filter-panel");
    expect(within(panel).getByRole("option", { name: "All providers" })).toHaveAttribute("aria-selected", "true");
    expect(within(panel).getByRole("option", { name: "OpenAI" })).toHaveAttribute("aria-selected", "false");
    expect(within(panel).getByRole("option", { name: "All providers" })).toHaveFocus();
  });

  it("commits one selected value, closes and restores the trigger focus", async () => {
    const onChange = vi.fn();
    render(<Filter onChange={onChange} />);
    const trigger = screen.getByRole("combobox", { name: "Provider" });
    await userEvent.click(trigger);
    await userEvent.click(screen.getByRole("option", { name: "Claude" }));
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("claude");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    expect(trigger).toHaveFocus();
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await userEvent.click(trigger);
    expect(screen.getByRole("option", { name: "Claude" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("option", { name: "Claude" })).toHaveFocus();
  });

  it("does not emit a change when the current option is activated", async () => {
    const onChange = vi.fn();
    render(<Filter onChange={onChange} />);
    const trigger = screen.getByRole("combobox", { name: "Provider" });
    await userEvent.click(trigger);
    await userEvent.click(screen.getByRole("option", { name: "All providers" }));
    expect(onChange).not.toHaveBeenCalled();
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(trigger).toHaveFocus();
  });

  it("navigates by keyboard without committing until activation", async () => {
    const onChange = vi.fn();
    render(<Filter onChange={onChange} />);
    screen.getByRole("combobox", { name: "Provider" }).focus();
    await userEvent.keyboard("{ArrowDown}{ArrowDown}");
    expect(screen.getByRole("option", { name: "OpenAI" })).toHaveFocus();
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("option", { name: "Claude" })).toHaveFocus();
    await userEvent.keyboard("{Home}{ArrowDown}{Enter}");
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("openai");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });

  it("cancels with Escape without changing the filter", async () => {
    const onChange = vi.fn();
    render(<Filter onChange={onChange} />);
    const trigger = screen.getByRole("combobox", { name: "Provider" });
    await userEvent.click(trigger);
    await userEvent.keyboard("{ArrowDown}{Escape}");
    expect(onChange).not.toHaveBeenCalled();
    expect(trigger).toHaveFocus();
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });

  it("dismisses outside without stealing focus from the next action", async () => {
    render(<><Filter /><button>Other action</button></>);
    await userEvent.click(screen.getByRole("combobox", { name: "Provider" }));
    await userEvent.click(screen.getByRole("button", { name: "Other action" }));
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Other action" })).toHaveFocus();
  });

  it("closes the previous filter when another one opens", async () => {
    render(<><Filter /><Filter ariaLabel="Type" /></>);
    await userEvent.click(screen.getByRole("combobox", { name: "Provider" }));
    await userEvent.click(screen.getByRole("combobox", { name: "Type" }));
    expect(screen.getAllByRole("listbox")).toHaveLength(1);
    expect(screen.getByRole("listbox", { name: "Type" })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Provider" })).toHaveAttribute("aria-expanded", "false");
  });

  it("closes the previous filter for click-only activation without pointer events", () => {
    render(<><Filter /><Filter ariaLabel="Type" /></>);
    fireEvent.click(screen.getByRole("combobox", { name: "Provider" }));
    fireEvent.click(screen.getByRole("combobox", { name: "Type" }));
    expect(screen.getAllByRole("listbox")).toHaveLength(1);
    expect(screen.getByRole("listbox", { name: "Type" })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Provider" })).toHaveAttribute("aria-expanded", "false");
    expect(within(screen.getByRole("listbox", { name: "Type" })).getByRole("option", { name: "All providers" })).toHaveFocus();
  });

  it("repositions after anchor and content changes without resetting keyboard focus", async () => {
    const anchorRef = createRef<HTMLButtonElement>();
    const menu = (expanded: boolean) => <>
      <button ref={anchorRef}>{expanded ? "Long selected batch label" : "All batches"}</button>
      <SupplierFilterMenu anchorRef={anchorRef} ariaLabel="Batches" onClose={vi.fn()} open role="menu" minWidth={256}>
        <button role="menuitemcheckbox" aria-checked={true} tabIndex={-1}>First batch</button>
        <button role="menuitemcheckbox" aria-checked={false} tabIndex={-1}>Last batch</button>
        {expanded && <button role="menuitem" tabIndex={-1}>Clear batches</button>}
      </SupplierFilterMenu>
    </>;
    const { rerender } = render(menu(false));
    const panel = screen.getByRole("menu", { name: "Batches" });
    let rect = { x: 40, y: 600, left: 40, right: 144, top: 600, bottom: 632, width: 104, height: 32, toJSON: () => ({}) };
    let contentHeight = 160;
    vi.spyOn(anchorRef.current!, "getBoundingClientRect").mockImplementation(() => rect);
    vi.spyOn(panel, "scrollHeight", "get").mockImplementation(() => contentHeight);
    fireEvent(window, new Event("resize"));
    expect(panel.style.left).toBe("40px");
    expect(panel.style.top).toBe("434px");
    await userEvent.keyboard("{End}");
    const last = screen.getByRole("menuitemcheckbox", { name: "Last batch" });
    expect(last).toHaveFocus();

    rect = { ...rect, x: 180, left: 180, right: 380, y: 540, top: 540, bottom: 572, width: 200 };
    contentHeight = 200;
    rerender(menu(true));
    expect(last).toHaveFocus();
    expect(panel.style.left).toBe("180px");
    expect(panel.style.top).toBe("334px");
  });

  it("clamps at the right edge and flips upward for a low trigger", async () => {
    render(<Filter />);
    const trigger = screen.getByRole("combobox", { name: "Provider" });
    const top = window.innerHeight - 40;
    vi.spyOn(trigger.parentElement!, "getBoundingClientRect").mockReturnValue({
      x: window.innerWidth - 90, y: top, left: window.innerWidth - 90,
      right: window.innerWidth - 10, top, bottom: top + 32,
      width: 80, height: 32, toJSON: () => ({}),
    });
    await userEvent.click(trigger);
    const panel = screen.getByRole("listbox");
    expect(parseFloat(panel.style.left)).toBeGreaterThanOrEqual(8);
    expect(parseFloat(panel.style.left) + parseFloat(panel.style.width)).toBeLessThanOrEqual(window.innerWidth - 8);
    expect(parseFloat(panel.style.top)).toBeLessThan(top);
    fireEvent(window, new Event("resize"));
    expect(screen.getByRole("listbox")).toBeInTheDocument();
  });

  it("supports type-ahead without committing a value", async () => {
    const onChange = vi.fn();
    render(<Filter onChange={onChange} />);
    await userEvent.click(screen.getByRole("combobox", { name: "Provider" }));
    await userEvent.keyboard("c");
    expect(screen.getByRole("option", { name: "Claude" })).toHaveFocus();
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.keyboard("{Enter}");
    expect(onChange).toHaveBeenCalledWith("claude");
  });


  it("handles an empty option list and still supports cancellation", async () => {
    render(<SupplierFilterSelect ariaLabel="Empty" label="Provider" value="" options={[]} onChange={vi.fn()} />);
    await userEvent.click(screen.getByRole("combobox", { name: "Empty" }));
    expect(screen.getByRole("listbox", { name: "Empty" })).toBeInTheDocument();
    expect(screen.queryByRole("option")).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });
});
