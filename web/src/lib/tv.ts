// web/src/lib/tv.ts
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// TV remote navigation, set up for Blofish (libfish's remote) and its Android TV app's bridge.

import { bridge as appBridge, configureRemote, type TvBridge } from "@libfish/web/lib/remote";
import { motionKey } from "@libfish/web/lib/motion";

// Blofish's Home is Discover ("/" opens it).
configureRemote({ key: "blofish.tv", bridge: "BlofishTV", home: ["/", "/discover"] });
motionKey("blofish.motion");

export { androidTvApp, startTv, tvMode } from "@libfish/web/lib/remote";
export { startMotion } from "@libfish/web/lib/motion";

/** Blofish's Android TV app's bridge (window.BlofishTV): libfish's TV shell's. */
export const bridge = () => appBridge<TvBridge>();
