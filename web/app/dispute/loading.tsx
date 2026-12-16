/** Council dispute panel loading state. Mirrors the header metrics and panels. */
export default function DisputeLoading() {
  return (
    <div className="container mx-auto max-w-5xl px-4 py-8 space-y-8" aria-busy="true">
      <div className="flex flex-col gap-4 border-b border-border-color/10 pb-6 md:flex-row md:items-center md:justify-between">
        <div className="space-y-3">
          <div className="shimmer h-3 w-44 rounded-none" />
          <div className="shimmer h-8 w-64 rounded-none" />
        </div>
        <div className="flex gap-4">
          <div className="shimmer h-14 w-32 rounded-none" />
          <div className="shimmer h-14 w-36 rounded-none" />
        </div>
      </div>
      <div className="space-y-6">
        {Array.from({ length: 2 }).map((_, index) => (
          <div key={index} className="shimmer h-64 rounded-none border border-border-color/20" />
        ))}
      </div>
    </div>
  );
}
