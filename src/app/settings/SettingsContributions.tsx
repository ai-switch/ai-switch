import { Fragment } from "react";
import type { SettingsContribution, SettingsContributionContext, SettingsSlot } from "../contributions";

export function SettingsContributions({ slot, contributions, context }: {
  slot: SettingsSlot;
  contributions: readonly SettingsContribution[];
  context: SettingsContributionContext;
}) {
  return <>{contributions.filter(item => item.slot === slot).sort((a,b) => a.order-b.order)
    .map(item => <Fragment key={item.id}>{item.render(context)}</Fragment>)}</>;
}
