use cosmwasm_schema::{cw_serde, QueryResponses};
use cosmwasm_std::{Addr, Binary, Uint128, Uint64};

#[cw_serde]
#[serde(deny_unknown_fields)]
pub struct InstantiateMsg {
    pub expected_chain_id: String,
    pub digital: String,
    pub physical: Option<String>,
}

#[cw_serde]
#[serde(deny_unknown_fields)]
pub struct ActionAuthorization {
    pub sequence: Uint64,
    pub expires_height: Uint64,
    pub signature: Binary,
}

#[cw_serde]
#[serde(deny_unknown_fields)]
pub enum ExecuteMsg {
    AssertMember {},
    InviteCard {
        address: String,
    },
    AcceptInvitation {},
    CancelInvitation {
        address: String,
    },
    RemoveCard {
        address: String,
    },
    Transfer {
        recipient: String,
        amount: Uint128,
    },
    Buy {
        token_id: String,
        listing_id: Uint64,
        price: Uint128,
    },
    List {
        token_id: String,
        /// Zero requires no active offer. Otherwise match the reviewed IPI Digital listing.
        expected_listing_id: Uint64,
        price: Uint128,
        expires_height: Uint64,
    },
    Cancel {
        token_id: String,
        /// Must match a positive, active listing ID.
        expected_listing_id: Uint64,
    },
    TransferNft {
        token_id: String,
        /// Zero requires no active offer. Otherwise match the offer being cleared.
        expected_listing_id: Uint64,
        recipient: String,
    },
    TransferPhysical {
        token_id: String,
        recipient: String,
        authorization: ActionAuthorization,
    },
}

#[cw_serde]
pub(crate) enum DigitalQuery {
    Listing { token_id: String },
}

#[cw_serde]
pub(crate) struct ListingResponse {
    pub listing: Option<ActiveListing>,
}

#[cw_serde]
pub(crate) struct ActiveListing {
    pub token_id: String,
    pub seller: Addr,
    pub listing_id: Uint64,
    pub price: Uint128,
    pub expires_height: Uint64,
}

// Deliberately narrower than CW721. The controller cannot choose the contract or send raw messages.
#[cw_serde]
pub(crate) enum CollectionMsg {
    Buy {
        token_id: String,
        listing_id: Uint64,
    },
    List {
        token_id: String,
        price: Uint128,
        expires_height: Uint64,
    },
    Cancel {
        token_id: String,
    },
    TransferNft {
        token_id: String,
        recipient: Addr,
        #[serde(skip_serializing_if = "Option::is_none")]
        authorization: Option<ActionAuthorization>,
    },
}

#[cw_serde]
#[derive(QueryResponses)]
#[serde(deny_unknown_fields)]
pub enum QueryMsg {
    #[returns(ConfigResponse)]
    Config {},
    #[returns(MemberResponse)]
    Member { address: String },
    #[returns(MembersResponse)]
    Members {
        start_after: Option<String>,
        limit: Option<u32>,
    },
    #[returns(InvitationResponse)]
    Invitation { address: String },
    #[returns(InvitationsResponse)]
    Invitations {
        start_after: Option<String>,
        limit: Option<u32>,
    },
    #[returns(HistoryResponse)]
    History {
        start_after: Option<Uint64>,
        limit: Option<u32>,
    },
    #[returns(PurchaseResponse)]
    Purchase { token_id: String },
}

#[cw_serde]
pub struct ConfigResponse {
    pub version: String,
    pub digital: Addr,
    pub physical: Option<Addr>,
    pub member_count: u64,
    pub chain_id: String,
    pub denom: String,
}

#[cw_serde]
pub struct AddressView {
    pub address: Addr,
}

#[cw_serde]
pub struct MemberResponse {
    pub member: Option<AddressView>,
}

#[cw_serde]
pub struct MembersResponse {
    pub members: Vec<AddressView>,
}

#[cw_serde]
pub struct InvitationResponse {
    pub invitation: Option<AddressView>,
}

#[cw_serde]
pub struct InvitationsResponse {
    pub invitations: Vec<AddressView>,
}

#[cw_serde]
pub struct Purchase {
    pub listing_id: Uint64,
    pub price: Uint128,
    pub height: Uint64,
    pub controller: Addr,
}

#[cw_serde]
pub struct PurchaseResponse {
    pub purchase: Option<Purchase>,
}

#[cw_serde]
pub struct HistoryEntry {
    pub id: Uint64,
    pub height: Uint64,
    pub action: String,
    pub controller: Addr,
    pub token_id: Option<String>,
    pub amount: Option<Uint128>,
    pub address: Option<Addr>,
}

#[cw_serde]
pub struct HistoryResponse {
    pub entries: Vec<HistoryEntry>,
}
