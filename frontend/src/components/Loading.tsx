import LoadingSpinner from "@/components/LoadingSpinner";

/** A centred spinner that fills the space it's given. */
export default function Loading() {
  return (
    <div className="loading_div">
      <LoadingSpinner size={15} speed="600ms" style={{ alignSelf: "center", justifySelf: "center" }} />
    </div>
  );
}
