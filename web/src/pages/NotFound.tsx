import { Link } from "react-router";
import { EmptyState } from "../components/ui";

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
