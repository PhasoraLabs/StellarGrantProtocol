"use client";

import { useEffect } from "react";
import Link from "next/link";
import { ErrorCard } from "@/components/ui/ErrorCard";
import { toUserFacingErrorMessage } from "@/lib/errors/userFacingMessage";

interface DashboardErrorProps {
  error: Error & { digest?: string };
  reset: () => void;
}

export default function DashboardError({ error, reset }: DashboardErrorProps) {
  useEffect(() => {
    console.error("[DashboardError]", error);
  }, [error]);

  return (
    <div className="container mx-auto max-w-2xl px-4 py-16">
      <ErrorCard
        title="Failed to load dashboard"
        message={toUserFacingErrorMessage(error)}
        onRetry={reset}
      />
      <div className="mt-4">
        <Link
          href="/"
          className="font-mono text-xs uppercase tracking-wider text-accent-secondary hover:underline"
        >
          ← Back to home
        </Link>
      </div>
    </div>
  );
}
