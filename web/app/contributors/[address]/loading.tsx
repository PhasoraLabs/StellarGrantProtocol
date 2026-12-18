export default function ContributorLoading() {
  return (
    <div className="container mx-auto max-w-3xl px-4 py-8" aria-busy="true" aria-label="Loading contributor profile">
      <div className="shimmer h-4 w-28" />
      <div className="mt-6 border border-border-color bg-surface p-6 ring-1 ring-border-color">
        <div className="flex items-start gap-4">
          <div className="shimmer h-12 w-12 shrink-0" />
          <div className="min-w-0 flex-1 space-y-4">
            <div className="shimmer h-5 w-64 max-w-full" />
            <div className="flex gap-4">
              <div className="shimmer h-3 w-20" />
              <div className="shimmer h-3 w-32" />
            </div>
            <div className="shimmer h-4 w-full max-w-md" />
          </div>
        </div>
      </div>
      <div className="mt-6 shimmer h-48 w-full" />
    </div>
  );
}
