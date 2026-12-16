import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The screenshots are already sized PNGs, so skip resizing and its Images binding.
  images: { unoptimized: true },
};

export default nextConfig;
