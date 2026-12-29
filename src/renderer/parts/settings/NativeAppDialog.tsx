import { useGT } from "gt-react";
import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { PrimaryButton } from "../../ui/PrimaryButton";

type NativeAppDialogProps = {
  isOpen: boolean;
  version: string;
  /** False also when the dialog is dismissed, such as with Escape. */
  onAnswer(accepted: boolean): void;
};

// Says what changes before the update that replaces this app with the native
// one is downloaded. Opened by the update button in Settings.
export function NativeAppDialog({ isOpen, version, onAnswer }: NativeAppDialogProps) {
  const gt = useGT();
  const dialogRef = useRef<HTMLDialogElement | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || dialog.open === isOpen) return;
    if (isOpen) dialog.showModal();
    else dialog.close();
  }, [isOpen]);

  return createPortal(
    <dialog
      ref={dialogRef}
      className="m-auto w-[min(440px,calc(100vw-32px))] rounded-xl border border-pix-border bg-pix-bg p-0 text-pix-text shadow-2xl backdrop:bg-black/60"
      aria-labelledby="native-app-title"
      aria-describedby="native-app-message"
      data-testid="native-app-dialog"
      onCancel={(event) => {
        event.preventDefault();
        onAnswer(false);
      }}
      // React also hands this to the Settings dialog around it, which would close too.
      onClose={(event) => event.stopPropagation()}
    >
      <div className="grid gap-4 p-5">
        <h2 id="native-app-title" className="m-0 text-base font-semibold text-pix-heading">
          {gt("Meet the new Pixvitta")}
        </h2>
        <div id="native-app-message" className="grid gap-2 text-sm leading-relaxed text-pix-muted">
          <p className="m-0">
            {gt("Pixvitta {version} leaves Electron behind. It's been rebuilt from scratch as a native app.", { version })}
          </p>
          <ul className="m-0 grid list-disc gap-1 pl-5 text-pix-text">
            <li>{gt("Starts much faster")}</li>
            <li>{gt("Smoother browsing, even in big folders")}</li>
            <li>{gt("More formats, like MKV, HEIC and JPEG XL")}</li>
          </ul>
          <p className="m-0">
            {gt("Your settings, recent sources and mixes come with you. If you use ExHentai, you'll need to sign in again.")}
          </p>
        </div>
        <div className="flex justify-end gap-2">
          <PrimaryButton
            type="button"
            className="min-h-9 border-transparent bg-transparent px-3 font-normal text-pix-muted hover:text-pix-text"
            data-testid="native-app-later"
            onClick={() => onAnswer(false)}
          >
            {gt("Not now")}
          </PrimaryButton>
          <PrimaryButton
            type="button"
            className="min-h-9 px-3"
            data-testid="native-app-download"
            onClick={() => onAnswer(true)}
          >
            {gt("Download")}
          </PrimaryButton>
        </div>
      </div>
    </dialog>,
    document.body
  );
}
