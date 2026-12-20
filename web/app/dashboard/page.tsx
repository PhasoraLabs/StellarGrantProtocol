"use client";

/**
 * Dashboard Page
 *
 * Wallet-guarded overview for the connected user. Displays:
 *   - WalletInfo card (address, XLM balance, reputation, network)
 *   - Four tabs controlled by ?tab= URL param:
 *       my-grants     — grants the user created
 *       funding       — grants the user has funded
 *       reviewing     — grants the user is reviewing
 *       watching      — bookmarked grants (local watchlist)
 */

import { useEffect, useState, useCallback, Suspense } from "react";
import { useSearchParams, useRouter } from "next/navigation";
import Link from "next/link";
import dynamic from "next/dynamic";
import { motion, AnimatePresence, useReducedMotion } from "framer-motion";
import { Download } from "lucide-react";
import { useWalletStore } from "@/lib/store/walletStore";
import { WalletInfo } from "@/components/wallet/WalletInfo";
import { WalletConnect } from "@/components/wallet/WalletConnect";
import { GrantCard, grantListVariants, grantCardVariants } from "@/components/grants/GrantCard";
import { WatchedGrantsPanel } from "@/components/grants/WatchedGrantsPanel";
import type { Grant } from "@/types";
import { EmptyState, PageHeader } from "@/components/ui";
import { exportDashboardActivityAsCSV } from "@/lib/utils/export";

const QRCode = dynamic(
  () => import("@/components/ui/QRCode").then((m) => m.QRCode),
  { ssr: false }
);

// ── Types ─────────────────────────────────────────────────────────────────────

type Tab = "my-grants" | "funding" | "reviewing" | "watching";

const TABS: { id: Tab; label: string }[] = [
  { id: "my-grants", label: "My Grants" },
  { id: "funding", label: "Grants I Fund" },
  { id: "reviewing", label: "Grants I Review" },
  { id: "watching", label: "Watching" },
];

// ── Helpers ───────────────────────────────────────────────────────────────────

function isValidTab(value: string | null): value is Tab {
  return (
    value === "my-grants" ||
    value === "funding" ||
    value === "reviewing" ||
    value === "watching"
  );
}

// ── Dashboard inner (needs useSearchParams so wrapped in Suspense) ─────────────

function DashboardContent() {
  const router = useRouter();
  const searchParams = useSearchParams();
  const rawTab = searchParams.get("tab");
  const activeTab: Tab = isValidTab(rawTab) ? rawTab : "my-grants";

  const address = useWalletStore((s) => s.address);
  const network = useWalletStore((s) => s.network);

  const prefersReduced = useReducedMotion();
  const [balance, setBalance] = useState<bigint | null>(null);
  const [reputation, setReputation] = useState<number | null>(null);
  const [grants, setGrants] = useState<Grant[]>([]);
  const [loading, setLoading] = useState(false);
  const [showQR, setShowQR] = useState(false);

  // Reset wallet info when address changes (render-time sync)
  const [prevAddress, setPrevAddress] = useState(address);
  if (address !== prevAddress) {
    setPrevAddress(address);
    setBalance(null);
    setReputation(null);
  }

  // Load wallet info (balance + reputation) when address changes
  useEffect(() => {
    if (!address) return;
    const walletAddress = address;

    const controller = new AbortController();
    
    async function loadWalletInfo() {
      try {
        // Route through the Next.js API proxy so X-Internal-Secret stays server-side.
        const res = await fetch(
          `/api/wallet/${encodeURIComponent(walletAddress)}/info`,
          {
            signal: controller.signal,
            cache: "no-store",
          },
        );
        if (res.ok) {
          const data = await res.json() as { balance?: number; reputation?: number };
          if (typeof data.balance === "number") setBalance(BigInt(Math.round(data.balance)));
          if (typeof data.reputation === "number") setReputation(data.reputation);
        }
      } catch (_err) {
        // API unavailable — leave as null (shimmer stays visible)
      }
    }

    void loadWalletInfo();
    return () => controller.abort();
  }, [address]);

  // Load grants for the active tab
  const fetchGrants = useCallback(async (tab: Tab, addr: string) => {
    setLoading(true);
    setGrants([]);
    try {
      const params = new URLSearchParams(
        tab === "my-grants"
          ? { owner: addr }
          : tab === "funding"
            ? { funder: addr }
            : { reviewer: addr },
      );
      // Same-origin proxy — never hit NEXT_PUBLIC_API_URL from the browser.
      const res = await fetch(`/api/grants?${params.toString()}`, {
        cache: "no-store",
      });
      if (res.ok) {
        const data = await res.json() as { grants?: Grant[]; data?: Grant[] };
        setGrants(data.grants ?? data.data ?? []);
      }
    } catch {
      // API unavailable — show empty state
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!address || activeTab === "watching") return;
    queueMicrotask(() => {
      void fetchGrants(activeTab, address);
    });
  }, [activeTab, address, fetchGrants]);

  function setTab(tab: Tab) {
    const params = new URLSearchParams(searchParams.toString());
    params.set("tab", tab);
    router.replace(`/dashboard?${params.toString()}`, { scroll: false });
  }

  function handleExportActivity() {
    const label = TABS.find((t) => t.id === activeTab)?.label ?? "Activity";
    exportDashboardActivityAsCSV(grants, label);
  }

  // ── Not connected (wallet tabs only) ───────────────────────────────────────
  if (!address && activeTab !== "watching") {
    return (
      <div className="min-h-screen flex flex-col items-center justify-center gap-6 px-4">
        <h1 className="text-2xl font-bold">Connect your wallet</h1>
        <p className="text-text-muted text-sm max-w-xs text-center">
          Your dashboard is personalised. Connect a wallet to view your grants, funding activity,
          and review assignments — or open the Watching tab for saved grants.
        </p>
        <div className="flex flex-wrap items-center justify-center gap-3">
          <Link
            href="/dashboard?tab=watching"
            className="font-mono text-xs uppercase tracking-wider text-accent-secondary hover:underline"
          >
            View watchlist →
          </Link>
          <WalletConnect />
        </div>
      </div>
    );
  }

  // ── Connected / watchlist ──────────────────────────────────────────────────
  return (
    <div className="container mx-auto px-4 py-8 max-w-4xl space-y-6">
      <PageHeader eyebrow="Dashboard" title="My Account" />

      {/* Wallet info card */}
      {address && (
        <div className="space-y-2">
          <WalletInfo
            address={address}
            network={network}
            balance={balance}
            reputation={reputation}
          />
          <button
            type="button"
            onClick={() => setShowQR(true)}
            className="font-mono text-xs text-accent-secondary hover:underline"
          >
            Show QR Code
          </button>
        </div>
      )}

      {/* QR Code modal */}
      {showQR && address && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70"
          role="dialog"
          aria-modal="true"
          aria-label="Wallet QR Code"
          onClick={() => setShowQR(false)}
        >
          <div
            className="bg-surface border border-border-color p-6 flex flex-col items-center gap-4 max-w-xs w-full"
            onClick={(e) => e.stopPropagation()}
          >
            <p className="font-mono text-xs text-text-muted uppercase tracking-wider">
              Your Wallet Address
            </p>
            <QRCode
              value={address}
              size={200}
              label={`${address.slice(0, 6)}…${address.slice(-4)}`}
              downloadable
            />
            <button
              type="button"
              onClick={() => setShowQR(false)}
              className="font-mono text-xs text-text-muted hover:text-text-primary underline transition-colors"
            >
              Close
            </button>
          </div>
        </div>
      )}

      {/* Tab bar */}
      <div className="flex gap-1 border-b border-border-color" role="tablist">
        {TABS.map((tab) => (
          <button
            key={tab.id}
            role="tab"
            aria-selected={activeTab === tab.id}
            onClick={() => setTab(tab.id)}
            className={[
              "px-4 py-2.5 text-sm font-medium transition-colors border-b-2 -mb-px",
              activeTab === tab.id
                ? "border-accent-primary text-accent-primary"
                : "border-transparent text-text-muted hover:text-text-primary",
            ].join(" ")}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {/* Tab content — AnimatePresence cross-fade on tab switch */}
      <AnimatePresence mode="wait">
        <motion.div
          key={activeTab}
          role="tabpanel"
          aria-label={TABS.find((t) => t.id === activeTab)?.label}
          initial={prefersReduced ? { opacity: 0 } : { opacity: 0, y: 8 }}
          animate={prefersReduced ? { opacity: 1 } : { opacity: 1, y: 0 }}
          exit={{ opacity: 0 }}
          transition={{ duration: prefersReduced ? 0.1 : 0.2, ease: "easeOut" as const }}
        >
          <AnimatePresence mode="wait">
            {activeTab === "watching" ? (
              <motion.div
                key="watching"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
              >
                <WatchedGrantsPanel />
              </motion.div>
            ) : loading ? (
              <motion.div
                key="loading"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                className="space-y-3"
              >
                {[1, 2, 3].map((n) => (
                  <div
                    key={n}
                    className="h-28 rounded-[4px] border border-border-color animate-pulse bg-surface/40"
                  />
                ))}
              </motion.div>
            ) : grants.length === 0 ? (
              <motion.div
                key="empty"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
              >
                <EmptyState
                  title={
                    activeTab === "my-grants"
                      ? "No grants created"
                      : activeTab === "funding"
                        ? "No grants funded"
                        : "No review assignments"
                  }
                  description={
                    activeTab === "my-grants"
                      ? "You haven't created any grants yet."
                      : activeTab === "funding"
                        ? "You haven't funded any grants yet."
                        : "You have no grants assigned for review."
                  }
                  action={
                    activeTab === "my-grants"
                      ? { label: "Create your first grant", href: "/grants/new" }
                      : undefined
                  }
                  size="sm"
                />
              </motion.div>
            ) : (
              <motion.div
                key="list"
                className="space-y-3"
                variants={grantListVariants}
                initial={prefersReduced ? {} : "hidden"}
                animate="visible"
              >
                <div className="flex items-center justify-between pb-1">
                  <p className="font-mono text-xs text-text-muted">
                    {grants.length} grant{grants.length !== 1 ? "s" : ""}
                  </p>
                  <button
                    type="button"
                    onClick={handleExportActivity}
                    className="inline-flex items-center gap-1.5 font-mono text-xs uppercase tracking-wider border border-border-color text-text-muted px-3 py-1.5 hover:border-accent-primary hover:text-accent-primary transition-colors"
                  >
                    <Download size={12} />
                    Export CSV
                  </button>
                </div>
                {grants.map((grant) => (
                  <motion.div
                    key={grant.id}
                    variants={prefersReduced ? {} : grantCardVariants}
                  >
                    <GrantCard
                      grant={{
                        id: Number(grant.id),
                        title: grant.title,
                        status: grant.status,
                        funded: grant.funded,
                        budget: grant.budget,
                        deadline: grant.deadline,
                        token: grant.token,
                        owner: grant.owner,
                      }}
                    />
                  </motion.div>
                ))}
              </motion.div>
            )}
          </AnimatePresence>
        </motion.div>
      </AnimatePresence>
    </div>
  );
}

// ── Page export ───────────────────────────────────────────────────────────────

export default function DashboardPage() {
  return (
    <Suspense>
      <DashboardContent />
    </Suspense>
  );
}
