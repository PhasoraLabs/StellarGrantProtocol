/** Reviewer queue loading state. Mirrors the header, filters, and milestone cards. */
export default function ReviewLoading() {
  return (
    <div className="min-h-screen bg-bg-primary text-text-primary">
      <div className="container mx-auto px-4 py-8 space-y-8" aria-busy="true">
        <div className="flex items-center justify-between gap-4">
          <div className="shimmer h-8 w-64 rounded-none" />
          <div className="shimmer h-10 w-40 rounded-none" />
        </div>
        <div className="flex flex-wrap gap-2">
          <div className="shimmer h-10 w-20 rounded-none" />
          <div className="shimmer h-10 w-36 rounded-none" />
          <div className="shimmer h-10 w-32 rounded-none" />
        </div>
        <div className="space-y-4">
          {Array.from({ length: 4 }).map((_, index) => (
            <div key={index} className="shimmer h-44 rounded-none border border-border-color" />
          ))}
        </div>
      </div>
    </div>
  );
}
