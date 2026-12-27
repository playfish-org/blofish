// web/src/pages/NotFound.tsx
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// The page shown for an address the app does not know.

import { Link } from "react-router";
import { EmptyState } from "@libfish/web/components/ui";

export default function NotFound() {
  return (
    <EmptyState
      icon="🔭"
      title="Nothing to see here"
      hint="That page doesn't exist."
      action={
        <Link className="btn btn-primary" to="/discover">
          Back to Discover
        </Link>
      }
    />
  );
}
