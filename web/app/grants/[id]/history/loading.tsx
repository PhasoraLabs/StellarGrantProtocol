export default function GrantHistoryLoading() {
  return (
    <div className="container mx-auto max-w-4xl px-4 py-8" aria-busy="true" aria-label="Loading grant transaction history">
      <div className="mb-6 flex items-center justify-between gap-4">
        <div className="shimmer h-7 w-64 max-w-full" />
        <div className="shimmer h-4 w-28" />
      </div>
      <div className="border border-border-color bg-surface ring-1 ring-border-color">
        {Array.from({ length: 5 }).map((_, index) => (
          <div key={index} className="flex h-14 items-center gap-4 border-b border-border-color/40 px-4 last:border-b-0">
            <div className="shimmer h-2 w-2 shrink-0 rounded-full" />
            <div className="shimmer h-3 w-32" />
            <div className="ml-auto hidden shimmer h-3 w-28 sm:block" />
            <div className="shimmer h-3 w-20" />
            <div className="shimmer h-3 w-16" />
          </div>
        ))}
      </div>
    </div>
  );
}
