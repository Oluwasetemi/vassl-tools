use serde::{Deserialize, Serialize};

/// Per-module grants for a non-admin user. Admins implicitly hold every grant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Permissions {
    pub inventory: bool,
    pub pricebook: bool,
    pub quotations: bool,
    pub delete: bool,
    pub price_edit: bool,
}

impl Permissions {
    pub const ALL: Self = Self {
        inventory: true,
        pricebook: true,
        quotations: true,
        delete: true,
        price_edit: true,
    };
}

/// Whether a user account may sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountStatus {
    Active,
    Deactivated,
}

/// Something a signed-in user may be allowed to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// Open the inventory module and change products or stock.
    Inventory,
    /// Open the price book and add price entries.
    Pricebook,
    /// Open quotations and projects and change them.
    Quotations,
    /// Delete any record.
    Delete,
    /// Change an existing price entry.
    PriceEdit,
    /// Manage users.
    Admin,
}

impl Permission {
    #[must_use]
    pub fn describe(self) -> &'static str {
        match self {
            Self::Inventory => "inventory access",
            Self::Pricebook => "price book access",
            Self::Quotations => "quotations access",
            Self::Delete => "permission to delete records",
            Self::PriceEdit => "permission to edit prices",
            Self::Admin => "administrator rights",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
    pub permissions: Permissions,
    pub must_change_password: bool,
    pub status: AccountStatus,
}

impl AuthUser {
    /// Single source of truth for authorization: views use it to hide controls and the data
    /// layer uses it to refuse writes.
    #[must_use]
    pub fn can(&self, permission: Permission) -> bool {
        if self.status != AccountStatus::Active {
            return false;
        }
        if self.is_admin {
            return true;
        }
        match permission {
            Permission::Inventory => self.permissions.inventory,
            Permission::Pricebook => self.permissions.pricebook,
            Permission::Quotations => self.permissions.quotations,
            Permission::Delete => self.permissions.delete,
            Permission::PriceEdit => self.permissions.price_edit,
            Permission::Admin => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(is_admin: bool, permissions: Permissions, status: AccountStatus) -> AuthUser {
        AuthUser {
            id: 1,
            username: "u".into(),
            is_admin,
            permissions,
            must_change_password: false,
            status,
        }
    }

    #[test]
    fn admin_can_do_everything() {
        let admin = user(true, Permissions::default(), AccountStatus::Active);
        assert!(admin.can(Permission::Admin));
        assert!(admin.can(Permission::Delete));
    }

    #[test]
    fn regular_user_follows_grants() {
        let clerk = user(
            false,
            Permissions {
                inventory: true,
                ..Permissions::default()
            },
            AccountStatus::Active,
        );
        assert!(clerk.can(Permission::Inventory));
        assert!(!clerk.can(Permission::Delete));
        assert!(!clerk.can(Permission::Admin));
    }

    #[test]
    fn deactivated_user_can_do_nothing() {
        let gone = user(true, Permissions::ALL, AccountStatus::Deactivated);
        assert!(!gone.can(Permission::Inventory));
    }
}
