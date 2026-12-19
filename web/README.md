# StellarGrants Protocol - Frontend

<div align="center">

**A Next.js 14 web application for the StellarGrants Protocol smart contract on the Stellar blockchain**

[![Next.js](https://img.shields.io/badge/Next.js-14-black)](https://nextjs.org/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5-blue)](https://www.typescriptlang.org/)
[![Stellar SDK](https://img.shields.io/badge/Stellar%20SDK-12.x-7D00FF)](https://stellar.github.io/js-stellar-sdk/)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)

[Getting Started](#getting-started) • [Documentation](#documentation) • [Contributing](./CONTRIBUTING.md) • [Wave Program](#wave-program)

</div>

---

## 🎯 Overview

The StellarGrants frontend is a **zero-backend** Next.js 14 web application that provides a complete user interface for the StellarGrants Protocol smart contract on the Stellar blockchain. It enables grant creators, contributors, and reviewers to interact with on-chain grant management flows — including creating grants, funding escrow, submitting milestone work, and participating in DAO-based approval voting — all through a clean, responsive web interface.

The frontend communicates directly with Soroban smart contracts via the Stellar JavaScript SDK and supports Stellar wallet connections through **Freighter**, **xBull**, and **Stellar Passkeys** (WebAuthn/Secp256r1).

### Key Features

- 🔐 **Wallet-First UX** — Connect any Stellar-compatible wallet in one click
- ⛓️ **Zero-Backend Architecture** — All state lives on-chain; frontend reads from Stellar RPC
- 🔄 **Real-Time Updates** — Subscribe to contract events via streaming RPC
- 🎨 **Modern UI** — Built with Tailwind CSS and shadcn/ui components
- 📱 **Responsive Design** — Works seamlessly on desktop and mobile devices
- 🌊 **Wave-Friendly** — Each UI section maps directly to a GitHub issue for contributors

## 🚀 Getting Started

### Prerequisites

| Tool | Version | Install |
|------|---------|---------|
| Node.js | >= 18.17 | [nodejs.org](https://nodejs.org) or [nvm](https://github.com/nvm-sh/nvm) |
| pnpm | >= 8 | `npm install -g pnpm` |
| Freighter Wallet | Latest | [Chrome Extension](https://freighter.app) |

### Installation

```bash
# Clone the repository
git clone https://github.com/your-org/stellargrant-fe.git
cd StellarGrant-fe

# Install frontend dependencies
cd web
pnpm install

# Copy environment variables
cp .env.example .env.local
# Edit .env.local with your testnet contract ID and API keys

# (Optional) Set up the mock API server
cd ../api
npm install
cd ../web

# Start development server
pnpm dev
```

The frontend application will be available at [http://localhost:3000](http://localhost:3000).

### Running the Mock API Server

The project includes a mock API server for development and testing. It provides endpoints for caching grant state and validating signed writes.

```bash
# From the repository root
cd api
npm install
npm run dev
```

The mock server runs on port 4000 by default. You can configure this via the `PORT` environment variable.

**API Endpoints:**
- `GET /health` - Health check endpoint
- `GET /grants` - List all grants
- `GET /grants/:id` - Get grant by ID
- `POST /milestone_proof` - Submit milestone proof with signature validation

**Running Both Services:**

For full development with the mock API, run both services in separate terminals:

```bash
# Terminal 1 - API Server
cd api
npm run dev

# Terminal 2 - Frontend
cd web
pnpm dev
```

### Environment Variables

Create a `.env.local` file in the root directory. **Never commit this file to version control.**

```env
# ── Stellar Network ───────────────────────────────────────
NEXT_PUBLIC_STELLAR_NETWORK=testnet
# Options: testnet | mainnet | futurenet

NEXT_PUBLIC_STELLAR_RPC_URL=https://soroban-testnet.stellar.org
# Mainnet: https://soroban.stellar.org

NEXT_PUBLIC_NETWORK_PASSPHRASE=Test SDF Network ; September 2015
# Mainnet: Public Global Stellar Network ; September 2015

# ── Contract ──────────────────────────────────────────────
NEXT_PUBLIC_CONTRACT_ID=CXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX
# Replace with your deployed StellarGrants contract address

# ── Token ─────────────────────────────────────────────────
NEXT_PUBLIC_NATIVE_TOKEN=CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC
# Native XLM asset contract on testnet

NEXT_PUBLIC_USDC_TOKEN=CBIELTK6YBZJU5UP2WWQEUCYKLPU6AUNZ2BQ4WWFEIE3USCIHMXQDAMA
# USDC on testnet (Circle / Stellar)

# ── IPFS (for milestone proof uploads) ────────────────────
NEXT_PUBLIC_IPFS_GATEWAY=https://gateway.pinata.cloud/ipfs
# Server-only; consumed by the /api/ipfs route.
PINATA_JWT=your_pinata_jwt

# ── Analytics (optional) ──────────────────────────────────
NEXT_PUBLIC_POSTHOG_KEY=
NEXT_PUBLIC_POSTHOG_HOST=https://app.posthog.com
```

⚠️ **Security Note**: Variables prefixed with `NEXT_PUBLIC_` are exposed to the browser. Never prefix secrets (API keys, private keys) with `NEXT_PUBLIC_`. Server-only secrets like `PINATA_JWT` are only available in API routes and server components.

## 📦 Tech Stack

| Technology | Version | Purpose |
|------------|---------|---------|
| **Next.js** | 16.x (App Router) | React framework, SSR, file-based routing |
| **TypeScript** | 5.x | Type safety across components and contract calls |
| **@stellar/stellar-sdk** | 13.x | Stellar network, transactions, XDR encoding |
| **@stellar/freighter-api** | 6.x | Freighter browser wallet integration |
| **Tailwind CSS** | 4.x | Utility-first styling |
| **shadcn/ui** | Latest | Accessible component primitives (Radix UI) |
| **Zustand** | 5.x | Lightweight global state for wallet + grants |
| **TanStack Query** | 5.x | Async data fetching, caching, background sync |
| **Zod** | 4.x | Runtime validation for form inputs and API responses |
| **React Hook Form** | 7.x | Form state and validation |
| **Vitest** | 1.x | Unit and component tests |
| **Playwright** | Latest | End-to-end browser tests |

## 📁 Project Structure

```
StellarGrant-fe/
├── api/                          # Mock API server (optional for development)
│   ├── src/
│   │   ├── index.ts              # API entry point and bootstrap
│   │   ├── app.ts                # Express app configuration
│   │   ├── config/               # Environment configuration
│   │   ├── db/                   # TypeORM data source
│   │   ├── entities/             # Database entities
│   │   ├── routes/               # API route handlers
│   │   ├── services/             # Business logic
│   │   └── soroban/              # Stellar contract integration
│   ├── tests/                   # E2E tests
│   ├── Dockerfile
│   └── package.json
├── web/              # Next.js frontend application
│   ├── app/                      # Next.js App Router
│   │   ├── layout.tsx            # Root layout (wallet provider, fonts)
│   │   ├── page.tsx              # Homepage / grant discovery
│   │   ├── grants/
│   │   │   ├── page.tsx          # Grant listing page
│   │   │   ├── [id]/
│   │   │   │   ├── page.tsx      # Grant detail view
│   │   │   │   ├── fund/page.tsx # Fund grant flow
│   │   │   │   └── milestones/
│   │   │   │       ├── page.tsx  # Milestone list
│   │   │   │       └── [idx]/page.tsx # Milestone detail + vote
│   │   │   └── create/page.tsx   # Create grant form
│   │   ├── profile/page.tsx      # Contributor profile
│   │   ├── leaderboard/page.tsx  # Contributor reputation board
│   │   └── api/                  # API routes (if any)
│   ├── components/
│   │   ├── ui/                   # shadcn/ui base components
│   │   ├── grants/               # Grant-specific components
│   │   ├── milestones/           # Milestone components
│   │   ├── wallet/               # Wallet connect components
│   │   └── layout/               # Header, Footer, Sidebar
│   ├── hooks/                    # Custom React hooks
│   │   ├── useWallet.ts          # Wallet connection and state
│   │   ├── useGrants.ts          # Grant data fetching
│   │   ├── useGrant.ts           # Single grant operations
│   │   ├── useMilestone.ts       # Milestone operations
│   │   ├── useContractTransaction.ts # Contract transaction handling
│   │   ├── useContractEvents.ts  # Event streaming
│   │   └── useIPFS.ts            # IPFS file upload
│   ├── lib/
│   │   ├── stellar/              # Stellar SDK wrappers
│   │   │   ├── client.ts         # RPC client singleton
│   │   │   ├── contract.ts       # Contract call helpers
│   │   │   └── events.ts         # Event streaming
│   │   ├── store/                # Zustand stores
│   │   ├── utils/                # Shared utilities
│   │   └── config/               # Configuration files
│   ├── types/                    # Global TypeScript types
│   ├── public/                   # Static assets
│   ├── tests/                    # Vitest unit tests
│   ├── e2e/                      # Playwright e2e tests
│   ├── .env.local                # Environment variables (not committed)
│   ├── .env.example              # Environment variable template
│   ├── next.config.ts
│   ├── tailwind.config.ts
│   └── package.json
├── client/                       # StellarGrants SDK (if applicable)
└── docker-compose.yml            # Docker compose configuration
```

## 🛠️ Available Scripts

### Frontend Scripts (web/)

| Command | Description |
|---------|-------------|
| `npm run dev` | Start development server with hot reload (Turbopack) |
| `npm run build` | Build optimized production bundle |
| `npm start` | Start production server |
| `npm run lint` | Run ESLint across all files |
| `npm test` | Run Vitest in watch mode |
| `npm run test:run` | Run Vitest once (CI-friendly, no watch) |
| `npm run test:e2e` | Run Playwright end-to-end tests |
| `npm run test:e2e:headed` | Run Playwright tests with a visible browser |
| `npm run test:e2e:report` | Open the last Playwright HTML report |
| `npm run analyze` | Bundle size analysis (@next/bundle-analyzer) |
| `npm run storybook` | Start Storybook component explorer on port 6006 |
| `npm run build-storybook` | Build a static Storybook export |
| `npm run mock` | Start the mock API server (port 4000) |
| `npm run dev:mock` | Start both the mock server and dev server concurrently |

### API Scripts (api/)

| Command | Description |
|---------|-------------|
| `npm run dev` | Start API development server with hot reload |
| `npm run build` | Build TypeScript to JavaScript |
| `npm start` | Start production API server |
| `npm run test:e2e` | Run API end-to-end tests |
| `npm run typeorm:sync` | Synchronize database schema |

## 🏗️ Architecture

### Zero-Backend Design

The StellarGrants frontend follows a **zero-backend architecture** — there is no custom API server. All data is sourced directly from the Stellar blockchain via RPC. Server Components handle initial data fetching, and Client Components manage wallet interaction and real-time updates.

### Data Flow

```
Browser                        Stellar Network
───────────────────────────    ─────────────────────────────

  Next.js Page (Server)   ──► Stellar RPC (simulateTransaction)
       │                           │                         
       │ initial data              │ read-only contract views
       ▼                           ▼                         
  React Component         ◄── ContractClient.ts             
  (Client)                         │                         
       │                           │                         
       │ wallet signs tx           │ submit transaction      
       ▼                           ▼                         
  Freighter / xBull  ──────► Stellar RPC (sendTransaction)  
  (Wallet Extension)                │                         
                                    │ events stream           
  EventListener ◄───────────────────┘                        
  (SSE / polling)
```

### Rendering Strategy

| Page / Component | Rendering | Reason |
|------------------|-----------|--------|
| `app/page.tsx` (Home) | Server Component | Static grant count + SEO metadata |
| `app/grants/page.tsx` | Server Component + ISR (60s) | Grant listing, revalidated frequently |
| `app/grants/[id]/page.tsx` | Server Component | Grant detail with SSR for SEO |
| Grant fund flow | Client Component | Wallet interaction required |
| Milestone vote UI | Client Component | Real-time vote count + wallet tx |
| Wallet connect button | Client Component | Browser-only wallet API |
| Event feed | Client Component (SSE) | Real-time contract events stream |

## 🔌 Wallet Integration

The frontend supports multiple Stellar wallet options through a shared `WalletAdapter` interface (`web/lib/wallets/types.ts`). All adapters expose the same three methods — `isAvailable()`, `getPublicKey()`, and `signTransaction()` — so the UI never needs to know which wallet is active.

Wallet state is managed by the `useWallet` hook backed by a Zustand store. Connect a wallet by calling `connect(type)` with one of the supported type strings; the hook lazy-imports the matching adapter so bundle size is unaffected on initial load.

```typescript
import { useWallet } from "@/hooks";

function ConnectButton() {
  const { address, isConnecting, connect, disconnect, error } = useWallet();

  if (address) {
    return <button onClick={disconnect}>{address.slice(0, 6)}…</button>;
  }
  return (
    <button onClick={() => connect("freighter")} disabled={isConnecting}>
      {isConnecting ? "Connecting…" : "Connect Freighter"}
    </button>
  );
}
```

### Freighter

[Freighter](https://freighter.app) is the primary Stellar browser wallet. The adapter wraps `@stellar/freighter-api` and normalises every failure mode into a typed `FreighterWalletError` with a stable `code` and an actionable message.

```typescript
import { FreighterAdapter, FreighterWalletError } from "@/lib/wallets/FreighterAdapter";

const adapter = new FreighterAdapter();              // optional: { injectionTimeoutMs: 5000 }
const pubkey  = await adapter.getPublicKey();        // triggers "connect site" prompt if needed
const signed  = await adapter.signTransaction(xdr, networkPassphrase);
```

**Error codes** (`FreighterWalletErrorCode`):

| Code | Cause | User action |
|------|-------|-------------|
| `NOT_INSTALLED` | Extension absent or not injected | Install / enable Freighter, reload |
| `LOCKED` | Wallet is locked | Unlock Freighter |
| `REJECTED` | User dismissed the popup | Re-approve in the extension |
| `NETWORK_MISMATCH` | Freighter is on a different network | Switch network in Freighter |
| `UNKNOWN` | Unclassified failure | See `error.message` |

```typescript
try {
  await adapter.getPublicKey();
} catch (err) {
  if (err instanceof FreighterWalletError) {
    console.log(err.code);    // "LOCKED" | "REJECTED" | …
    console.log(err.message); // actionable, human-readable
  }
}
```

**Standalone utilities** (importable without an adapter instance):

| Export | Signature | Purpose |
|--------|-----------|---------|
| `waitForFreighterInjection` | `(timeoutMs?: number) => Promise<boolean>` | Poll for `window.freighter` injection |
| `classifyFreighterMessage` | `(message: string) => FreighterMessageErrorCode` | Map a raw error string to an error code |
| `toFreighterWalletError` | `(raw: unknown) => FreighterWalletError` | Normalise any thrown value into a typed error |
| `verifySignedTransactionMatchesOriginal` | `(originalXdr, signedXdr, passphrase) => void` | Assert hash, source, and sequence match |

### Albedo

[Albedo](https://albedo.link) is a browser-based Stellar wallet that opens a pop-up window for each request (no extension required). The adapter requires pop-ups to be allowed for your site.

```typescript
import { AlbedoAdapter } from "@/lib/wallets/AlbedoAdapter";

const adapter = new AlbedoAdapter(networkPassphrase);
const pubkey  = await adapter.getPublicKey();     // opens Albedo pop-up
const signed  = await adapter.signTransaction(xdr, networkPassphrase);
```

Key behaviour differences from Freighter:

- **No persistent session.** `useWallet` clears any persisted Albedo address on page reload; `getPublicKey()` always opens a fresh pop-up.
- **Account binding.** The adapter records the account from `getPublicKey()` and verifies that the same account signs every transaction. A signature from a different account throws `"Albedo signed with a different account…"`.
- **Pop-up guard.** Blocked or dismissed pop-ups are caught and re-thrown with a friendly message.

**Standalone utilities:**

| Export | Signature | Purpose |
|--------|-----------|---------|
| `verifySignedTransactionMatchesOriginal` | `(originalXdr, signedXdr, passphrase) => void` | Hash / source / sequence match check |
| `verifySignedByExpectedAccount` | `(signedXdr, passphrase, expectedPubkey) => void` | Cryptographic signature verification for the expected keypair |

### WalletAdapter interface

Any object satisfying `WalletAdapter` from `web/lib/wallets/types.ts` can be passed directly to `useWalletStore` for custom wallet integrations:

```typescript
import type { WalletAdapter } from "@/lib/wallets/types";

const myAdapter: WalletAdapter = {
  name: "MyWallet",
  isAvailable: () => Boolean(window.myWallet),
  getPublicKey: async () => { /* … */ },
  signTransaction: async (txXdr, networkPassphrase) => { /* … */ },
  disconnect: async () => { /* optional teardown */ },
};
```

## 🪝 Custom Hooks Reference

All hooks are exported from `web/hooks/index.ts` and can be imported from `@/hooks`.

### Core data hooks

#### `useGrant(grantId, options?)`

Fetches and subscribes to a single grant.

```typescript
import { useGrant } from "@/hooks";

const { data, isLoading, error, refetch } = useGrant("42");
// data: { grant: Grant, milestones: Milestone[], completedMilestones: number, isWatched: boolean }
```

| Parameter | Type | Description |
|-----------|------|-------------|
| `grantId` | `string` | Grant ID to fetch |
| `options.refetchInterval` | `number` | Background poll interval in ms (default: 15 000) |
| `options.enabled` | `boolean` | Disable the query while `false` |

Calls `GET /api/grants/:id`. Background polls every 15 s. Converts budget/funded/deadline fields to `bigint`. Calls `notFound()` on 404 so Next.js serves the error boundary automatically.

---

#### `useGrants(options?)`

Paginated, filterable list of all grants.

```typescript
import { useGrants } from "@/hooks";

const { data, isLoading, fetchNextPage, hasNextPage, setStatus, setSort, setQ } = useGrants({
  status: "open",
  sort: "newest",
  syncWithUrl: true,   // mirrors filters to URL query params
});
```

| Option | Type | Default |
|--------|------|---------|
| `status` | `"open" \| "active" \| "completed" \| "cancelled"` | — |
| `sort` | `"newest" \| "funded" \| "deadline"` | — |
| `token` | `"XLM" \| "USDC" \| "all"` | — |
| `q` | `string` | — |
| `page` | `number` | `1` |
| `syncWithUrl` | `boolean` | `false` |

---

#### `useMyGrants()`

Grants owned or funded by the connected wallet. Query is disabled until a wallet is connected.

```typescript
const { data, isLoading, isEmpty } = useMyGrants();
// data: { owned: Grant[], funded: Grant[] }
```

---

#### `useMilestone(grantId, milestoneIdx)`

Fetches a single milestone with derived review state for the connected wallet.

```typescript
const {
  milestone, votes, isReviewer, isRecipient,
  hasVoted, currentVote, approvalCount, rejectionCount,
} = useMilestone("42", 0);
```

---

#### `useVoting({ grantId, milestoneIdx })`

Manages the full vote flow for a milestone, including an optimistic update and a confirmation dialog.

```typescript
const {
  hasVoted, currentVote, isSubmitting,
  vote,                         // vote(true) = approve, vote(false) = reject → opens dialog
  confirmationDialog,           // { isOpen, openConfirmation, closeConfirmation, submitConfirmedVote }
  error,
} = useVoting({ grantId: "42", milestoneIdx: 0 });
```

Applies an optimistic update immediately, then signs and submits via `useContractTransaction`. Reverts on failure. Invalidates `["milestone", …]` and `["grant", …]` queries on success.

---

#### `useFundGrant()`

Wallet balance loader and fund-grant action.

```typescript
const {
  fund,              // fund({ grantId, amount, token }) → Promise<FundGrantResult>
  txStatus,          // "idle" | "validating" | "signing" | "submitting" | "confirmed" | "failed"
  txHash,
  explorerUrl,
  error,
  reset,
  walletBalance,     // { xlm: bigint, usdc: bigint }
  isBalanceLoading,
} = useFundGrant();
```

Validates amount > 0 and amount ≤ wallet balance before attempting the transaction.

---

#### `useFunders(grantId, pageSize?)`

Paginated funder list for a grant.

```typescript
const { funders, hasMore, loadMore, isLoading } = useFunders("42", 10);
// funders: { address: string, amount: bigint }[]
```

---

#### `useGrantBalances({ contractAddress, pollInterval?, enabled?, onChange? })`

Polls on-chain token balances for a grant's escrow contract.

```typescript
const { balances, xlmBalance, isLoading, lastUpdated } = useGrantBalances({
  contractAddress: "CXXX…",
  pollInterval: 15_000,
  onChange: (current, previous) => console.log("balance changed"),
});
```

---

#### `useGrantHistory(grantId)`

Cursor-paginated grant history grouped by date.

```typescript
const { records, groupedByDate, hasMore, loadMore } = useGrantHistory("42");
// groupedByDate: { date: string, records: GrantHistoryRecord[] }[]
```

Background polls every 60 s and merges new records without replacing existing ones.

---

#### `useReputation(address)`

Contributor reputation from both on-chain and API sources.

```typescript
const { score, grantsCompleted, totalEarned, scoreInfo } = useReputation(address);
// scoreInfo.tooltipContent is a preformatted tooltip string
```

---

### Wallet hooks

#### `useWallet()`

Adapter-agnostic wallet state. Backed by Zustand; persists wallet type across page reloads and restores Freighter sessions on mount.

```typescript
const {
  address,          // string | null
  isConnected,      // boolean
  isConnecting,     // boolean
  network,          // "testnet" | "mainnet" | "futurenet"
  walletType,       // "freighter" | "albedo" | null
  connect,          // (type: "freighter" | "albedo") => Promise<void>
  disconnect,       // () => void
  signTransaction,  // (xdr: string) => Promise<string>
  error,            // string | null
} = useWallet();
```

---

### Transaction hooks

#### `useContractTransaction()`

Full 6-step Soroban transaction lifecycle: build → simulate → assemble → sign → submit → poll.

```typescript
const { execute, isPending, isSuccess, txHash, error, reset } = useContractTransaction();

await execute({
  method: "vote_on_milestone",
  args: [grantId, milestoneIdx, approve],
  // — or — xdr: prebuiltXdr,
});
```

Retries up to 3× on `TRY_AGAIN_LATER`, polls every 2 s up to 60 s for confirmation. Maps failures to typed `ContractTransactionError` codes: `WALLET_NOT_CONNECTED`, `USER_REJECTED`, `METHOD_NOT_FOUND`, `SIMULATION_FAILED`, `TRANSACTION_FAILED`.

---

#### `useContractEvents(options?)`

Real-time contract event feed. Connects via SSE (`EventSource`) with a polling fallback.

```typescript
const {
  events,            // ContractEvent[]  (max 100, newest first)
  latestEvent,
  isConnected,
  connectionStatus,  // "connecting" | "connected" | "disconnected" | "error"
  clearEvents,
} = useContractEvents({ grantId: "42" });
```

Event types: `GrantFunded`, `MilestoneSubmitted`, `MilestoneApproved`, `MilestoneRejected`, `PayoutReleased`.

---

#### `useMultiSig(options)`

Collects signatures from multiple signers and submits when the weight threshold is reached.

```typescript
const {
  status,           // MultiSigStatus
  isReady,          // true when enough signatures collected
  addSignature,     // (publicKey, signedXdr) => void
  markDeclined,     // (publicKey) => void
  submitWhenReady,  // () => Promise<void>
} = useMultiSig({ threshold, signers, baseXdr });
```

---

### Storage & preference hooks

#### `useGrantDraft()`

Auto-saves a partial grant form to `localStorage` with a 72-hour expiry and an undo-able discard flow.

```typescript
const {
  draft,
  saveDraft,
  clearDraft,
  requestDiscardDraft,   // opens confirmation dialog
  confirmDiscardDraft,   // clears storage; shows 8 s undo toast
  undoDiscardDraft,      // restores snapshot during the undo window
  hasDraft,
  draftAge,              // human-readable, e.g. "2 hours ago"
} = useGrantDraft();
```

---

#### `useOptimisticGrant(initialGrant, initialMilestones?)`

Instant UI updates before on-chain confirmation.

```typescript
const {
  grant, milestones,
  isPending, txStage,
  applyMutation,     // (mutation) → TransactionTracker
  setConfirmed,      // (grant, milestones?) — replace with confirmed chain data
  rollback,
} = useOptimisticGrant(grant, milestones);
```

---

#### `useWatchlist()`

Per-wallet grant watchlist persisted to `localStorage`, synced across tabs.

```typescript
const { watchedIds, isWatched, toggle, add, remove, clear } = useWatchlist();
```

---

#### `useNotifications()`

In-app notifications from WebSocket events and `stellar:toast` CustomEvents, persisted per wallet (capped at 50).

```typescript
const { notifications, unreadCount, markAsRead, markAllAsRead, clearAll } = useNotifications();
```

---

#### `useUserPreferences()`

Typed user preferences (display, notifications, dev flags) in `localStorage`, synced across tabs.

```typescript
const { preferences, setPreferences, reset } = useUserPreferences();
// preferences: {
//   addressFormat: "short" | "medium" | "full"
//   xlmDecimals: 2 | 4 | 7
//   dateFormat: "relative" | "absolute"
//   theme: "light" | "dark" | "auto"
//   notifyOnFunding, notifyOnMilestoneSubmit, notifyOnVote, notifyOnPayout: boolean
//   showTxHashes, debugMode: boolean
// }
```

---

### IPFS hooks

#### `useIPFS()`

Upload files or JSON objects to IPFS via Pinata, with upload progress.

```typescript
const { upload, uploadText, cid, isUploading, uploadProgress, error, reset } = useIPFS();

const cid = await upload(file);              // File or plain object (auto-serialised)
const cid = await uploadText("hello", "readme.txt");
```

---

#### `useIPFSContent(cid)`

Fetch and display text content from IPFS, trying multiple gateways with module-level deduplication.

```typescript
const { content, contentType, isLoading, error, gatewayUsed, retry } = useIPFSContent(cid);
```

---

### Utility hooks

#### `useStellarGrants()`

Access the SDK client, logger, and SDK instance from the nearest `StellarGrantsProvider`.

```typescript
import { StellarGrantsProvider, useStellarGrants } from "@/hooks";

function MyComponent() {
  const { sdk, client, logger } = useStellarGrants();
}

export default function App() {
  return (
    <StellarGrantsProvider debug={process.env.NODE_ENV !== "production"}>
      <MyComponent />
    </StellarGrantsProvider>
  );
}
```

---

#### `useAddressFormat()`

Returns a memoized address formatter respecting the user's `addressFormat` preference.

```typescript
const format = useAddressFormat();
format("GCEZWKCA5VLDNRLN3RPRJMRZOX3Z6G5CHCGZDD3HR1CZJW)") // → "GCEZWK…J2CZJW"
```

---

#### `useRelativeTime(timestamp)`

Formats a timestamp as a human-readable relative string, updated every 60 s. Accepts `Date`, `bigint` unix seconds (Soroban native), `number`, or `string`.

```typescript
const label = useRelativeTime(grant.deadline); // "2d ago" | "just now" | "Mar 15, 2025"
```

---

#### `useCopyToClipboard(resetMs?)`

Copies text to clipboard with a timed `isCopied` flag and automatic toast notifications.

```typescript
const { copy, isCopied, error } = useCopyToClipboard(2000);
<button onClick={() => copy(address)}>{isCopied ? "Copied!" : "Copy"}</button>
```

---

#### `useNetworkStatus()`

Tracks browser online/offline state, API and RPC reachability, and detects wallet/app network mismatches.

```typescript
const { isOnline, apiReachable, rpcReachable, isNetworkMismatch, walletNetwork } = useNetworkStatus();
```

---

#### `useKeyboardShortcuts(shortcuts)`

Register global keyboard shortcuts with optional multi-key sequences.

```typescript
useKeyboardShortcuts([
  { key: "g h", description: "Go home",    action: () => router.push("/") },
  { key: "/",   description: "Focus search", action: () => searchRef.current?.focus() },
]);
```

---

#### `useFocusTrap(active)`

Traps Tab/Shift+Tab focus inside a container while `active` is `true`. Returns a `ref` to attach to the container element.

```typescript
const trapRef = useFocusTrap(isModalOpen);
<div ref={trapRef}>{/* modal content */}</div>
```



## 📄 Pages & Routes

### Home (`/`)
Landing page showing protocol stats, featured grants, and a call-to-action for new contributors.

### Grant Listing (`/grants`)
Paginated, filterable list of all grants stored on-chain.

**Query Parameters:**
- `status`: `open | active | completed | cancelled`
- `token`: `XLM | USDC | all`
- `page`: number (pagination)
- `sort`: `newest | funded | deadline`
- `q`: string (search query)

### Grant Detail (`/grants/[id]`)
Full grant page showing metadata, funding progress, milestone list, reviewer panel, and event history.

### Create Grant (`/grants/create`)
Multi-step form for creating a new grant on-chain. Wallet connection required.

### Fund Grant (`/grants/[id]/fund`)
Dedicated funding flow for depositing XLM or USDC into a grant's escrow.

### Milestone Detail (`/grants/[id]/milestones/[idx]`)
Shows a single milestone's submitted proof, vote count, reviewer list, and action buttons.

### Profile (`/profile`)
Shows the connected wallet's contributor profile: registered GitHub handle, skills, grants participated in, milestones completed, and reputation score.

### Leaderboard (`/leaderboard`)
Contributor reputation board showing top contributors by reputation score.

## 🧪 Testing

### Unit & Component Tests (Vitest)

```bash
# Watch mode (default — re-runs on file change)
npm test

# Single pass — use this in CI or before opening a PR
npm run test:run
```

Tests live in `web/tests/hooks/` and co-located `*.test.tsx` / `*.test.ts` files in `web/hooks/__tests__/`.

Coverage areas include every custom hook, both wallet adapters (`FreighterAdapter`, `AlbedoAdapter`), and pure utility functions exported alongside the hooks.

### End-to-End Tests (Playwright)

```bash
# Headless (CI)
npm run test:e2e

# Headed — watch the browser
npm run test:e2e:headed

# View the HTML report from the last run
npm run test:e2e:report
```

E2E tests live in `web/e2e/` and run against a testnet-connected dev server.

### Storybook

```bash
# Interactive component explorer on http://localhost:6006
npm run storybook

# Build a static export
npm run build-storybook
```

Wallet-related stories live in `web/stories/wallet/`.

## 🚢 Deployment

### Vercel (Recommended)

```bash
# Install Vercel CLI
pnpm add -g vercel

# Deploy to preview
vercel

# Deploy to production
vercel --prod
```

Set all environment variables in the Vercel dashboard under **Project → Settings → Environment Variables**. Use separate values for Preview (testnet) and Production (mainnet) environments.

### Docker

```bash
# Build Docker image
docker build -t stellar-grants-frontend .

# Run locally
docker run -p 3000:3000 \
  -e NEXT_PUBLIC_STELLAR_NETWORK=testnet \
  -e NEXT_PUBLIC_CONTRACT_ID=CXXX... \
  stellar-grants-frontend
```

## 🌊 Wave Program

The StellarGrants frontend contributes directly to the **Stellar Wave Program** on Drips. Frontend-specific issues are labeled with `drips-wave` and are eligible for Wave Point rewards.

**Wave Tip**: Frontend issues with UI screenshots in the PR description earn faster reviews.

See [CONTRIBUTING.md](./CONTRIBUTING.md) for detailed contribution guidelines.

## 📚 Documentation

- [Frontend Documentation](./docs/FRONTEND.md) - Complete technical documentation
- [API Reference](./docs/API.md) - Contract interaction patterns
- [Component Library](./docs/COMPONENTS.md) - UI component documentation
- [Testing Guide](./docs/TESTING.md) - Testing strategies and examples

## 🤝 Contributing

We welcome contributions! Please see [CONTRIBUTING.md](./CONTRIBUTING.md) for details on:

- Code of conduct
- Development workflow
- Pull request process
- Coding standards
- Issue reporting

## 📄 License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## 🔗 Links

- **Protocol Contract**: [StellarGrants Smart Contract](https://stellar.expert/explorer/testnet/contract/CXXX...)
- **Stellar Documentation**: [developers.stellar.org](https://developers.stellar.org)
- **Soroban Docs**: [soroban.stellar.org](https://soroban.stellar.org)
- **Wave Program**: [drips.network/wave/stellar](https://drips.network/wave/stellar)
- **GitHub Issues**: [Issues](https://github.com/your-org/stellargrant-fe/issues)

## 🙏 Acknowledgments

- Built for the Stellar ecosystem
- Powered by Soroban smart contracts
- Supported by the Stellar Development Foundation
- Community-driven through the Wave Program

---

<div align="center">

**Fix. Merge. Earn. 🌊** | [drips.network/wave/stellar](https://drips.network/wave/stellar)

Made with ❤️ for the Stellar community

</div>
