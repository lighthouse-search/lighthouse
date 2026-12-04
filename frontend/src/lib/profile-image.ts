import { useEffect, useState } from "react";
import { api } from "@/lib/api";

// An object URL for a profile's image (or a member's), loaded through the server's Wikimedia proxy (the browser never
// contacts Wikimedia). Null until it's loaded, or if it can't be.
export function useProfileImage(url: string | null): string | null {
    const [src, setSrc] = useState<string | null>(null);

    useEffect(() => {
        setSrc(null);
        if (!url) { return; }

        let current = true;
        let objectUrl: string | null = null;
        api().query.profile_image(url)
            .then((blob) => {
                if (!current) { return; }
                objectUrl = URL.createObjectURL(blob);
                setSrc(objectUrl);
            })
            .catch(() => {});

        return () => {
            current = false;
            if (objectUrl) { URL.revokeObjectURL(objectUrl); }
        };
    }, [url]);

    return src;
}
