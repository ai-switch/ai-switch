import { Fragment, useEffect, useState, type ReactNode } from "react";
import { AnimatePresence } from "motion/react";
import { MotionPage, type MotionDirection } from "../components/motion/MotionPrimitives";
import type { ScreenContribution } from "./contributions";
import { ScreenOutlet } from "./screens/ScreenOutlet";
import { ScreenBoundary } from "./screens/ScreenBoundary";
export type AppShellProps = {
  activeScreen:string;screens:readonly ScreenContribution[];navigationDirection:MotionDirection;
  onFallback:(route:string)=>void;renderFrame:(content:ReactNode)=>ReactNode;
  renderPersistent:(screen:ScreenContribution,active:boolean,content:ReactNode)=>ReactNode;
  renderUnknown:(route:string)=>ReactNode;
  onScreenError?:()=>void;
};
export function AppShell(props:AppShellProps) {
  const [visited,setVisited]=useState<ReadonlySet<string>>(()=>new Set());
  const current=props.screens.find(item=>item.route===props.activeScreen);
  const persistent=current?.access.allowed && current.mount==="after-first-visit";
  useEffect(()=>{if(persistent && current)setVisited(previous=>previous.has(current.id)?previous:new Set([...previous,current.id]));},[persistent,current?.id]);
  const fallback=current && !current.access.allowed ? current.access.fallback : null;
  useEffect(()=>{if(fallback && props.screens.some(item=>item.route===fallback && item.access.allowed))props.onFallback(fallback);},[fallback,props.onFallback,props.screens]);
  return <>
    {props.screens.filter(item=>item.mount==="after-first-visit" && item.access.allowed && (visited.has(item.id)||item.route===props.activeScreen)).map(item=><Fragment key={item.id}>{props.renderPersistent(item,item.route===props.activeScreen,<ScreenBoundary render={item.render} resetKey={props.activeScreen} onError={props.onScreenError}/>)}</Fragment>)}
    {!persistent && props.renderFrame(<AnimatePresence initial={false} mode="wait"><MotionPage key={props.activeScreen} direction={props.navigationDirection}><ScreenOutlet activeScreen={props.activeScreen} screens={props.screens} renderUnknown={props.renderUnknown} onScreenError={props.onScreenError}/></MotionPage></AnimatePresence>)}
  </>;
}
