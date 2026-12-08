// The generic primitives. Nothing here knows about Magic or about this app.

export { Badge, type BadgeProps } from "./Badge.tsx";
export { Banner, type BannerProps } from "./Banner.tsx";
export { Box, type BoxProps } from "./Box.tsx";
export { Button, type ButtonProps } from "./Button.tsx";
export { ButtonLink, type ButtonLinkProps } from "./ButtonLink.tsx";
export { Checkbox, type CheckboxProps } from "./Checkbox.tsx";
export { Chevron } from "./Chevron.tsx";
export { Byline } from "./Byline.tsx";
export { Chip, type ChipProps } from "./Chip.tsx";
export { ConfirmDialog, type ConfirmDialogProps } from "./ConfirmDialog.tsx";
export { ContextMenu, type ContextMenuProps, type ContextMenuTarget } from "./ContextMenu.tsx";
export { Dialog, type ArtRef, type DialogProps } from "./Dialog.tsx";
export { DiffView, type DiffLine } from "./DiffView.tsx";
export { Dot, type DotProps } from "./Dot.tsx";
export { EmptyState, type EmptyStateProps } from "./EmptyState.tsx";
export { ErrorLine, type ErrorLineProps } from "./ErrorLine.tsx";
export { ErrorPanel, type ErrorPanelProps } from "./ErrorPanel.tsx";
export { Eyebrow } from "./Eyebrow.tsx";
export { Field, type FieldProps } from "./Field.tsx";
export { placeNear, type PlaceOptions, type Side } from "./floating.ts";
export { useLocalStorage } from "./hooks.ts";
export { Icon, type IconName, type IconProps } from "./Icon.tsx";
export { IconButton, type IconButtonProps } from "./IconButton.tsx";
export { Toolbar, ToolbarSeparator } from "./Toolbar.tsx";
export { Kbd } from "./Kbd.tsx";
export { KeyValue, type KeyValueProps } from "./KeyValue.tsx";
export { Loading } from "./Loading.tsx";
export { Menu, type MenuItem, type MenuProps } from "./Menu.tsx";
export { MultiSelect, type MultiSelectProps } from "./MultiSelect.tsx";
export { Meter, type MeterProps } from "./Meter.tsx";
export { Page, type PageProps } from "./Page.tsx";
export { PageHeader, type PageHeaderProps } from "./PageHeader.tsx";
export { Popover, type PopoverProps } from "./Popover.tsx";
export { ResizeHandle, type ResizeHandleProps } from "./ResizeHandle.tsx";
export { Row, type RowProps } from "./Row.tsx";
export { Section, type SectionProps } from "./Section.tsx";
export { Segmented, type SegmentedProps } from "./Segmented.tsx";
export { Select, type SelectOption, type SelectProps } from "./Select.tsx";
export { Spacer } from "./Spacer.tsx";
export { SplitPane, type SplitPaneProps } from "./SplitPane.tsx";
export { Stack, type Gap, type StackProps } from "./Stack.tsx";
export { Stepper, type StepperProps } from "./Stepper.tsx";
export { ClickableRow, Table, type ClickableRowProps } from "./Table.tsx";
export { Tabs, type TabSpec, type TabsProps } from "./Tabs.tsx";
export { Text, type TextProps } from "./Text.tsx";
export { TextArea, type TextAreaProps } from "./TextArea.tsx";
export { TextField, type TextFieldProps } from "./TextField.tsx";
export { ToastProvider, useToast, type ToastOptions } from "./Toast.tsx";
export { tokenPx } from "./tokens.ts";
export { pressesFocusedControl, useHotkeys, type HotkeyOptions } from "./useHotkeys.ts";

export { CounterControl } from "./CounterControl.tsx";

export { Pill } from "./Pill.tsx";

export { Explainer } from "./Explainer.tsx";
export { useNearView } from "./useNearView.ts";
