/** Search loading state. Mirrors the search field, discovery cards, and list. */
export default function SearchLoading() {
  return (
    <div className="container mx-auto max-w-6xl px-4 py-8 space-y-8" aria-busy="true">
      <div className="shimmer h-3 w-20 rounded-none" />
      <div className="shimmer h-12 w-full rounded-none" />
      <section className="space-y-4">
        <div className="shimmer h-5 w-32 rounded-none" />
        <div className="grid gap-4 md:grid-cols-2">
          {Array.from({ length: 4 }).map((_, index) => (
            <div key={index} className="shimmer h-40 rounded-none" />
          ))}
        </div>
      </section>
      <section className="space-y-4">
        <div className="shimmer h-5 w-40 rounded-none" />
        <div className="shimmer h-48 w-full rounded-none border border-border-color" />
      </section>
    </div>
  );
}
