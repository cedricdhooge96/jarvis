import { createContext, use, useRef, type ComponentProps, type ReactNode, type RefObject } from "react";
import { bareIconControl } from "./bareIconControl";
import { useTooltip } from "./Tooltip";

type Picker = RefObject<HTMLInputElement | null>;

const PickerContext = createContext<Picker | null>(null);

export type FilePickerProps = {
  /** The file input's `accept`: the extensions it offers. */
  accept: string;
  multiple: boolean;
  /** The files the user chose, in the order the browser lists them. */
  onFiles(files: File[]): void;
  /** Its `FilePicker.Trigger`, and whatever sits around it. */
  children: ReactNode;
  /** The input's hook for the tests (`file-input`, `file-input-add`). */
  "data-part"?: string;
};

/**
 * The one hidden `<input type=file>` and the control that opens it (`FilePicker.Trigger`).
 * Nobody sees or tabs to the input; the trigger opens it. Its value is cleared after each pick,
 * so the same file picked again is a change again.
 */
function FilePickerRoot({ accept, multiple, onFiles, children, "data-part": dataPart }: FilePickerProps) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <PickerContext value={input}>
      {children}
      <input
        ref={input}
        type="file"
        accept={accept}
        multiple={multiple}
        hidden
        tabIndex={-1}
        data-part={dataPart}
        onChange={(event) => {
          const files = [...(event.target.files ?? [])];
          event.target.value = "";
          if (files.length > 0) {
            onFiles(files);
          }
        }}
      />
    </PickerContext>
  );
}

export type FilePickerTriggerProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "aria-label"> & {
  /** An icon says nothing to a screen reader, so the name is required. */
  "aria-label": string;
};

/** The picker the part sits in; a part outside a FilePicker throws. */
function usePicker(part: string): Picker {
  const picker = use(PickerContext);
  if (picker === null) {
    throw new Error(`FilePicker.${part} is used outside a FilePicker`);
  }
  return picker;
}

/** The paperclip (`.clip`): a button that opens its picker's file input. Inside a multi-line field its host places it at the bottom right (`TextArea`); anywhere else it sits in the flow. */
function Trigger({ onClick, ...button }: FilePickerTriggerProps) {
  const picker = usePicker("Trigger");
  // Its name as a tooltip, as an `IconButton`'s (spec item 11).
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(button["aria-label"], button);
  return (
    <>
      <button
        type="button"
        {...button}
        {...trigger}
        className={bareIconControl({ look: "clip" })}
        onClick={(event) => {
          onClick?.(event);
          picker.current?.click();
        }}
      />
      {tooltip}
    </>
  );
}

export const FilePicker = Object.assign(FilePickerRoot, { Trigger });
