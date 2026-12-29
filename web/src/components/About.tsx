// web/src/components/About.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Blofish's About and start-up update question: its version, the TV app's, and updating either.

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { BlofishMark } from "@libfish/web/components/icons";
import { AboutDialog, newerTvApp, newerWebBuild, PAGE_BUILD, PAGE_VERSION, sawUpdate, statusOf, useLaunchUpdate, type AboutStatus, type UpdateOffer } from "@libfish/web/components/About";
import { bridge } from "../lib/tv";

/**
 * Whether there's an update: the Android TV app's first (a newer release on GitHub: UPDATE has the
 * app install it), else a newer Blofish on the server than this page (deployed since it was
 * opened: UPDATE reloads). The server itself is updated by its deploy.
 */
/** (`fresh`: GitHub is asked now, as About does, not at most every half hour.) */
async function findUpdate(fresh = false): Promise<UpdateOffer | null> {
  return (await newerTvApp({ tv: bridge(), repo: "playfish-org/blofish", tag: "blofish-tv-", name: "Blofish", fresh })) ?? newerWebBuild("Blofish");
}

function Dialog({ status, onUpdate, onClose, closeLabel }: { status: AboutStatus; onUpdate: () => void; onClose: () => void; closeLabel?: string }) {
  const [updating, setUpdating] = useState(false);
  const tv = bridge();
  const appVersion = tv?.appVersion?.() ?? null;
  return (
    <AboutDialog
      name="Blofish"
      mark={<BlofishMark size={64} />}
      version={PAGE_VERSION}
      build={PAGE_BUILD}
      lines={appVersion ? [`Android TV app ${appVersion}`] : undefined}
      status={status}
      updating={updating}
      onUpdate={() => {
        setUpdating(true);
        onUpdate();
      }}
      onClose={onClose}
      closeLabel={closeLabel}
      extra={
        tv && (
          <button type="button" className="btn btn-ghost btn-sm" onClick={() => tv.changeServer()}>
            Change Blofish's address…
          </button>
        )
      }
    />
  );
}

/** The About dialog: the versions, and an update when there is one (looked for as it opens). */
export default function About({ onClose }: { onClose: () => void }) {
  const q = useQuery({ queryKey: ["update"], queryFn: () => findUpdate(true), staleTime: 0, gcTime: 0, retry: false });
  sawUpdate(q.data);
  return (
    <Dialog
      status={statusOf(q)}
      onUpdate={() => {
        q.data?.install();
        onClose();
      }}
      onClose={onClose}
    />
  );
}

/** At start-up (and coming back to the front), in the background: an update found asks once. */
export function LaunchUpdate() {
  const { offer, decline } = useLaunchUpdate(findUpdate);
  if (!offer) return null;
  return (
    <Dialog
      status={{ state: "available", title: offer.title, detail: offer.detail, action: "Update" }}
      onUpdate={() => {
        decline();
        offer.install();
      }}
      onClose={decline}
      closeLabel="No thanks"
    />
  );
}
