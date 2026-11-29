import { Button } from "./Button";

function reloadPage(): void {
  window.location.reload();
}

export type ReloadButtonProps = {
  /** Reloads the page; the browser's reload by default (a test passes its own). */
  reload?: () => void;
};

/**
 * The page's Reload: a remote tab older than its engine (`4400`) can only reload. The one action
 * both places that say so share: the engine banner and the pair screen.
 */
export function ReloadButton({ reload = reloadPage }: ReloadButtonProps) {
  return (
    <Button data-action="page-reload" onClick={() => reload()}>
      Reload
    </Button>
  );
}
