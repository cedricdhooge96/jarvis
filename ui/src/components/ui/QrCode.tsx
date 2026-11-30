import { useMemo } from "react";
import { encode } from "uqr";
import { recipe } from "./recipe";

/** The quiet zone, in modules, on each side: the 4 the QR standard asks (ISO/IEC 18004); the encoder counts it in its `size`. */
export const QR_BORDER = 4;

/** Board 7.4's 140px picture; it keeps its size on the phone (a camera reads it from the desktop's screen). */
const qrCode = recipe({ base: "block size-35 flex-none", variants: {}, defaults: {} });

export type QrCodeProps = {
  /** The text it holds: the engine's pair address (D5), never one the HUD builds. */
  value: string;
  /** Its name, as it shows no words: "QR code to pair a phone". */
  label: string;
};

/**
 * A QR code (user-flow P6 T9, board 7.4): `uqr`'s matrix drawn here as one SVG path of unit squares, dark modules
 * (`--color-qr-module`) on a light ground (`--color-qr-ground`) with a quiet zone of `QR_BORDER` modules. No
 * `renderSVG` string and no `innerHTML`: React draws every part. The matrix is `data[row][column]`; the squares'
 * edges are crisp, so a scaled picture stays sharp. Error correction `M`: the default `L` breaks on a screen's glare.
 */
export function QrCode({ value, label }: QrCodeProps) {
  const { size, modules } = useMemo(() => {
    const { data, size: side } = encode(value, { ecc: "M", border: QR_BORDER });
    const squares = data.flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : [])));
    return { size: side, modules: squares.join("") };
  }, [value]);
  return (
    <svg role="img" aria-label={label} viewBox={`0 0 ${size} ${size}`} shapeRendering="crispEdges" className={qrCode()} data-part="qr-code">
      <rect data-part="qr-ground" width={size} height={size} className="fill-qr-ground" />
      <path data-part="qr-modules" d={modules} className="fill-qr-module" />
    </svg>
  );
}
