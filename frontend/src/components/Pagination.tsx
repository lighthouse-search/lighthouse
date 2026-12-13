interface PaginationProps {
    onShowMore: () => void;
    loading: boolean;
    /** Why the last page didn't load, if it didn't; the button then tries again. */
    error: string | null;
}

/** "Show more results" under a list that's loaded a page at a time. */
export default function Pagination({ onShowMore, loading, error }: PaginationProps) {
    return (
        <div className="flex flex-col gap-y-2 items-center w-full">
            {error && <p className="text-sm text-neutral-500">{error}</p>}
            <button
                type="button"
                onClick={onShowMore}
                disabled={loading}
                aria-busy={loading}
                className="w-full rounded-lg border border-(--surface-subtle-border) bg-(--surface-subtle) py-2.5 text-sm font-medium text-neutral-700 shadow-none hover:!filter-none hover:border-(--surface-subtle-border-hover) hover:bg-neutral-100 disabled:cursor-default disabled:text-neutral-400"
            >
                {loading ? "Loading…" : error ? "Try again" : "Show more results"}
            </button>
        </div>
    );
}
