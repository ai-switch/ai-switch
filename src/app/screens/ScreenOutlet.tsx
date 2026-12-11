import type { ReactNode } from "react";
import type { ScreenContribution } from "../contributions";
import { ScreenBoundary } from "./ScreenBoundary";

export function ScreenOutlet({
  activeScreen,
  screens,
  renderUnknown,
  onScreenError,
}: {
  activeScreen: string;
  screens: readonly ScreenContribution[];
  renderUnknown: (route: string) => ReactNode;
  onScreenError?: () => void;
}) {
  const screen = screens.find((item) => item.route === activeScreen);
  if (!screen) {
    return (
      <ScreenBoundary render={() => renderUnknown(activeScreen)} resetKey={activeScreen} onError={onScreenError} />
    );
  }
  if (!screen.access.allowed || screen.mount !== "while-active") return null;
  return (
    <ScreenBoundary render={screen.render} resetKey={activeScreen} onError={onScreenError} />
  );
}
