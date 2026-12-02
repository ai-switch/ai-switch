//! Supplier filter state helpers. Filters only affect display; they never
//! mutate the underlying account records.

export type SupplierFilterState = {
  vendor: string;
  source: string;
  model: string;
  slot: string;
};

export type FilterableAccount = {
  id: string;
  vendor?: string | null;
  source?: string | null;
  model?: string | null;
  slot?: string | null;
};

export const emptySupplierFilters: SupplierFilterState = {
  vendor: "",
  source: "",
  model: "",
  slot: "",
};

export function filterAccounts<T extends FilterableAccount>(
  accounts: T[],
  filters: SupplierFilterState,
): T[] {
  return accounts.filter((account) =>
    (!filters.vendor || account.vendor === filters.vendor)
    && (!filters.source || account.source === filters.source)
    && (!filters.model || account.model === filters.model)
    && (!filters.slot || account.slot === filters.slot),
  );
}

/** Clear filters that no longer match any account after a vendor is removed. */
export function clearInvalidFilters<T extends FilterableAccount>(
  accounts: T[],
  filters: SupplierFilterState,
): SupplierFilterState {
  const next = { ...filters };
  const keys = ["vendor", "source", "model", "slot"] as const;
  // A value that no account carries any more cannot be a valid selection.
  for (const key of keys) {
    if (next[key] && !accounts.some((account) => account[key] === next[key])) next[key] = "";
  }
  // Then drop filters that still make the remaining set empty.
  for (const key of keys) {
    if (!next[key]) continue;
    if (filterAccounts(accounts, { ...next, [key]: "" }).length === 0) next[key] = "";
  }
  return next;
}
