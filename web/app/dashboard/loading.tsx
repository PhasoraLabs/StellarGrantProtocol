/** Dashboard loading state. Mirrors the wallet card, tabs, and grant list. */
export default function DashboardLoading() {
  return (
    <div className="container mx-auto max-w-4xl px-4 py-8 space-y-6" aria-busy="true">
      <div className="space-y-3">
        <div className="shimmer h-3 w-28 rounded-none" />
        <div className="shimmer h-8 w-48 rounded-none" />
      </div>
      <div className="shimmer h-32 rounded-none border border-border-color" />
      <div className="flex gap-1 border-b border-border-color">
        {Array.from({ length: 4 }).map((_, index) => (
          <div key={index} className="shimmer h-10 w-28 rounded-none" />
        ))}
      </div>
      <div className="space-y-3">
        {Array.from({ length: 3 }).map((_, index) => (
          <div key={index} className="shimmer h-28 rounded-none border border-border-color" />
        ))}
      </div>
    </div>
  );
}
