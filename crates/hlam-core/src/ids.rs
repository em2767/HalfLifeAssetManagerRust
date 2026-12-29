//! Typed index ids used by the editable model (no pointer graphs).

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub usize);

        impl $name {
            #[inline]
            pub const fn index(self) -> usize {
                self.0
            }
        }
    };
}

id_type!(
    /// Index into `EditableStudioModel::bones`.
    BoneId
);
id_type!(
    /// Index into `EditableStudioModel::bone_controllers`.
    BoneControllerId
);
id_type!(
    /// Index into `EditableStudioModel::hitboxes`.
    HitboxId
);
id_type!(
    /// Index into `EditableStudioModel::sequences`.
    SequenceId
);
id_type!(
    /// Index into `EditableStudioModel::sequence_groups`.
    SequenceGroupId
);
id_type!(
    /// Index into `EditableStudioModel::bodyparts`.
    BodypartId
);
id_type!(
    /// Index into `EditableStudioModel::bodyparts[..].models`.
    SubModelId
);
id_type!(
    /// Index into `EditableStudioModel::textures`.
    TextureId
);
id_type!(
    /// Index into `EditableStudioModel::attachments`.
    AttachmentId
);
id_type!(
    /// Index into a sequence's pivots.
    PivotId
);
id_type!(
    /// Index into a sequence's events.
    EventId
);
id_type!(
    /// Index into `EditableStudioModel::pose_parameters`.
    PoseParamId
);
