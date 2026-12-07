import type { ReactNode } from "react";
import type { ScreenContribution } from "../contributions";
export function ScreenOutlet({activeScreen,screens,renderUnknown}:{activeScreen:string;screens:readonly ScreenContribution[];renderUnknown:(route:string)=>ReactNode}) {
  const screen = screens.find(item=>item.route===activeScreen);
  if(!screen)return <>{renderUnknown(activeScreen)}</>;
  if(!screen.access.allowed || screen.mount!=="while-active")return null;
  return <>{screen.render()}</>;
}
