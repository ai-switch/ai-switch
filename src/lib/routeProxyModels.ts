import type { FetchedRouteModel } from "./api/types";
import { getTransport } from "./transport";

/** Read the local catalog through the management transport, even with the gateway stopped. */
export function fetchRouteProxyModels(platform: string): Promise<FetchedRouteModel[]> {
  return getTransport().call("list_route_proxy_catalog", { platform });
}
