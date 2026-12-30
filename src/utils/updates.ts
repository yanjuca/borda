export interface UpdateCheckResult {
  status: "up-to-date" | "update-available" | "error";
  currentVersion: string;
  latestVersion: string;
  releaseUrl: string;
  setupDownloadUrl?: string;
  notes?: string;
  errorMessage?: string;
}

function parseSemver(v: string): [number, number, number] {
  const clean = v.trim().replace(/^v/i, "").split("-")[0];
  const parts = clean.split(".").map((n) => parseInt(n, 10) || 0);
  return [parts[0] ?? 0, parts[1] ?? 0, parts[2] ?? 0];
}

export function isNewerVersion(latest: string, current: string): boolean {
  const [la, lb, lc] = parseSemver(latest);
  const [ca, cb, cc] = parseSemver(current);
  if (la !== ca) return la > ca;
  if (lb !== cb) return lb > cb;
  return lc > cc;
}

export async function checkForBordaUpdate(
  currentVersion: string,
): Promise<UpdateCheckResult> {
  const fallbackUrl = "https://github.com/yanjuca/borda/releases/latest";
  try {
    const res = await fetch(
      "https://api.github.com/repos/yanjuca/borda/releases/latest",
      {
        headers: { Accept: "application/vnd.github+json" },
        cache: "no-store",
      },
    );
    if (!res.ok) {
      return {
        status: "error",
        currentVersion,
        latestVersion: currentVersion,
        releaseUrl: fallbackUrl,
        errorMessage: `GitHub respondeu ${res.status}`,
      };
    }
    const data = (await res.json()) as {
      tag_name?: string;
      html_url?: string;
      body?: string;
      assets?: { name?: string; browser_download_url?: string }[];
    };
    const latestVersion = (data.tag_name ?? currentVersion).replace(/^v/i, "");
    const releaseUrl = data.html_url ?? fallbackUrl;
    const setupAsset = data.assets?.find((a) =>
      a.name?.toLowerCase().endsWith("-setup.exe"),
    );

    const hasUpdate = isNewerVersion(latestVersion, currentVersion);
    return {
      status: hasUpdate ? "update-available" : "up-to-date",
      currentVersion,
      latestVersion,
      releaseUrl,
      setupDownloadUrl: setupAsset?.browser_download_url,
      notes: data.body,
    };
  } catch (err) {
    return {
      status: "error",
      currentVersion,
      latestVersion: currentVersion,
      releaseUrl: fallbackUrl,
      errorMessage:
        err instanceof Error ? err.message : "Sem conexão com o GitHub",
    };
  }
}
