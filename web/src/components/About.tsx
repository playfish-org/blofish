// web/src/components/About.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Blofish's About and start-up update question: its version, and reloading into a newer one.

import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { BlofishMark } from "@libfish/web/components/icons";
import { AboutDialog, newerWebBuild, PAGE_BUILD, PAGE_VERSION, sawUpdate, statusOf, useLaunchUpdate, type AboutStatus } from "@libfish/web/components/About";

/**
 * An update here is a newer Blofish on the server than this page (deployed since it was opened):
 * UPDATE reloads the page with it. The server itself is updated by its deploy.
 */
const findUpdate = () => newerWebBuild("Blofish");

function Dialog({ status, onUpdate, onClose, closeLabel }: { status: AboutStatus; onUpdate: () => void; onClose: () => void; closeLabel?: string }) {
  const [updating, setUpdating] = useState(false);
  return (
    <AboutDialog
      name="Blofish"
      mark={<BlofishMark size={64} />}
      version={PAGE_VERSION}
      build={PAGE_BUILD}
      status={status}
      updating={updating}
      onUpdate={() => {
        setUpdating(true);
        onUpdate();
      }}
      onClose={onClose}
      closeLabel={closeLabel}
    />
  );
}

/** The About dialog: the version, and an update when there is one (looked for as it opens). */
export default function About({ onClose }: { onClose: () => void }) {
  const q = useQuery({ queryKey: ["update"], queryFn: findUpdate, staleTime: 0, gcTime: 0, retry: false });
  sawUpdate(q.data);
  return <Dialog status={statusOf(q)} onUpdate={() => q.data?.install()} onClose={onClose} />;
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
