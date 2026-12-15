// Execute the tracked Wasm against the in-memory IPI application. All keys,
// validators, funds and blocks are private to the test process.
package vault_test

import (
	"bytes"
	"compress/gzip"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"testing"
	"time"

	errorsmod "cosmossdk.io/errors"
	"cosmossdk.io/log"
	"cosmossdk.io/x/feegrant"
	wasm "github.com/CosmWasm/wasmd/x/wasm/types"
	abci "github.com/cometbft/cometbft/abci/types"
	cmtproto "github.com/cometbft/cometbft/proto/tendermint/types"
	cmt "github.com/cometbft/cometbft/types"
	dbm "github.com/cosmos/cosmos-db"
	"github.com/cosmos/cosmos-sdk/baseapp"
	"github.com/cosmos/cosmos-sdk/client/flags"
	clienttx "github.com/cosmos/cosmos-sdk/client/tx"
	"github.com/cosmos/cosmos-sdk/testutil/sims"
	sdk "github.com/cosmos/cosmos-sdk/types"
	sdkerrors "github.com/cosmos/cosmos-sdk/types/errors"
	"github.com/cosmos/cosmos-sdk/types/tx/signing"
	authsigning "github.com/cosmos/cosmos-sdk/x/auth/signing"
	auth "github.com/cosmos/cosmos-sdk/x/auth/types"
	bank "github.com/cosmos/cosmos-sdk/x/bank/types"
	"github.com/cosmos/evm/crypto/ethsecp256k1"
	evmflags "github.com/cosmos/evm/server/flags"
	ipid "github.com/ipicoin/ipi-testnet/chain"
	"github.com/ipicoin/ipi-testnet/chain/config"
	"github.com/stretchr/testify/require"
)

const (
	denom          = "aipi"
	initialBalance = 1_000_000_000_000_000_000
	deposit        = 500_000_000_000_000_000
	storeFee       = 7_500_000_000_000_000
	// Match Wallet's CARD_VAULT gas limits and fees.
	createFee  = 2_250_000_000_000_000
	executeFee = 1_200_000_000_000_000
)

func coins(amount int64) sdk.Coins { return sdk.NewCoins(sdk.NewInt64Coin(denom, amount)) }

type controller struct {
	key     *ethsecp256k1.PrivKey
	address sdk.AccAddress
}

func newController(t *testing.T) controller {
	t.Helper()
	key, err := ethsecp256k1.GenerateKey()
	require.NoError(t, err)
	return controller{key, sdk.AccAddress(key.PubKey().Address())}
}

type chain struct {
	*ipid.EVMD
	t        *testing.T
	proposer []byte
	start    time.Time
}

func newChain(t *testing.T, creator controller) *chain {
	t.Helper()
	opts := sims.AppOptionsMap{flags.FlagHome: t.TempDir(), evmflags.EVMChainID: config.EVMChainID}
	app := ipid.NewExampleApp(log.NewNopLogger(), dbm.NewMemDB(), nil, true, opts, baseapp.SetChainID(config.CosmosChainID))
	t.Cleanup(func() { require.NoError(t, app.Close()) })
	validator := cmt.NewMockPV()
	pub, err := validator.GetPubKey()
	require.NoError(t, err)
	oldDenom := sdk.DefaultBondDenom
	sdk.DefaultBondDenom = denom
	genesis, err := sims.GenesisStateWithValSet(app.AppCodec(), app.DefaultGenesis(),
		cmt.NewValidatorSet([]*cmt.Validator{cmt.NewValidator(pub, 1)}),
		[]auth.GenesisAccount{
			auth.NewBaseAccountWithAddress(sdk.AccAddress(pub.Address())),
			auth.NewBaseAccountWithAddress(creator.address),
		},
		bank.Balance{Address: creator.address.String(), Coins: coins(initialBalance)})
	sdk.DefaultBondDenom = oldDenom
	require.NoError(t, err)
	state, err := json.Marshal(ipid.ApplyGenesisOverrides(app.AppCodec(), genesis))
	require.NoError(t, err)
	params := cmt.DefaultConsensusParams().ToProto()
	ch := &chain{EVMD: app, t: t, proposer: pub.Address(), start: time.Unix(1_700_000_000, 0).UTC()}
	_, err = app.InitChain(&abci.RequestInitChain{
		ChainId: app.ChainID(), InitialHeight: 1, Time: ch.start,
		ConsensusParams: &params, AppStateBytes: state,
	})
	require.NoError(t, err)
	ch.block()
	return ch
}

func (ch *chain) ctx() sdk.Context {
	h := ch.LastBlockHeight()
	return ch.NewUncachedContext(false, cmtproto.Header{ChainID: ch.ChainID(), Height: h, Time: ch.start.Add(time.Duration(h) * time.Second)})
}

func (ch *chain) block(txs ...[]byte) []*abci.ExecTxResult {
	ch.t.Helper()
	height := ch.LastBlockHeight() + 1
	block, err := ch.FinalizeBlock(&abci.RequestFinalizeBlock{
		Height: height, Time: ch.start.Add(time.Duration(height) * time.Second),
		ProposerAddress: ch.proposer, Hash: make([]byte, 32), Txs: txs,
	})
	require.NoError(ch.t, err)
	require.Len(ch.t, block.TxResults, len(txs))
	_, err = ch.Commit()
	require.NoError(ch.t, err)
	return block.TxResults
}

func (ch *chain) sign(c controller, granter sdk.AccAddress, gas uint64, fee int64, msg sdk.Msg) []byte {
	t := ch.t
	t.Helper()
	account := ch.AccountKeeper.GetAccount(ch.ctx(), c.address)
	require.NotNil(t, account)
	cfg := ch.TxConfig()
	builder := cfg.NewTxBuilder()
	require.NoError(t, builder.SetMsgs(msg))
	builder.SetGasLimit(gas)
	builder.SetFeeAmount(coins(fee))
	if granter != nil {
		builder.SetFeeGranter(granter)
	}
	seq := account.GetSequence()
	const mode = signing.SignMode_SIGN_MODE_DIRECT
	require.NoError(t, builder.SetSignatures(signing.SignatureV2{
		PubKey: c.key.PubKey(), Data: &signing.SingleSignatureData{SignMode: mode}, Sequence: seq,
	}))
	sig, err := clienttx.SignWithPrivKey(t.Context(), mode, authsigning.SignerData{
		Address: c.address.String(), ChainID: ch.ChainID(), AccountNumber: account.GetAccountNumber(),
	}, builder, c.key, cfg, seq)
	require.NoError(t, err)
	require.NoError(t, builder.SetSignatures(sig))
	raw, err := cfg.TxEncoder()(builder.GetTx())
	require.NoError(t, err)
	return raw
}

func (ch *chain) success(tx []byte) *abci.ExecTxResult {
	ch.t.Helper()
	result := ch.block(tx)[0]
	require.Zero(ch.t, result.Code, result.Log)
	require.Positive(ch.t, result.GasUsed)
	return result
}

func (ch *chain) balance(a sdk.AccAddress) int64 {
	return ch.BankKeeper.GetBalance(ch.ctx(), a, denom).Amount.Int64()
}

func event(t *testing.T, result *abci.ExecTxResult, name string) string {
	t.Helper()
	for _, e := range result.Events {
		for _, a := range e.Attributes {
			if a.Key == name {
				return a.Value
			}
		}
	}
	t.Fatalf("no %s attribute", name)
	return ""
}

func (ch *chain) createVault(c controller) sdk.AccAddress {
	t := ch.t
	t.Helper()
	code, err := os.ReadFile(os.Getenv("IPI_VAULT_TEST_WASM"))
	require.NoError(t, err)
	digest := sha256.Sum256(code)
	var buf bytes.Buffer
	writer := gzip.NewWriter(&buf)
	_, err = writer.Write(code)
	require.NoError(t, err)
	require.NoError(t, writer.Close())
	stored := ch.success(ch.sign(c, nil, 5_000_000, storeFee, &wasm.MsgStoreCode{
		Sender: c.address.String(), WASMByteCode: buf.Bytes(),
	}))
	codeID, err := strconv.ParseUint(event(t, stored, "code_id"), 10, 64)
	require.NoError(t, err)
	info := ch.WasmKeeper.GetCodeInfo(ch.ctx(), codeID)
	require.NotNil(t, info)
	require.Equal(t, digest[:], info.CodeHash)
	created := ch.success(ch.sign(c, nil, 1_500_000, createFee, &wasm.MsgInstantiateContract{
		Sender: c.address.String(), CodeID: codeID, Label: "Card Vault trial",
		Msg: []byte("{}"), Funds: coins(deposit),
	}))
	addr, err := sdk.AccAddressFromBech32(event(t, created, "_contract_address"))
	require.NoError(t, err)
	instance := ch.WasmKeeper.GetContractInfo(ch.ctx(), addr)
	require.NotNil(t, instance)
	require.Equal(t, codeID, instance.CodeID)
	require.Empty(t, instance.Admin)
	return addr
}

func (ch *chain) allowance(vault, card sdk.AccAddress, cap int64) {
	t := ch.t
	t.Helper()
	grant, err := ch.FeeGrantKeeper.GetAllowance(ch.ctx(), vault, card)
	if cap == noAllowance {
		require.ErrorIs(t, err, sdkerrors.ErrNotFound)
		return
	}
	require.NoError(t, err)
	require.IsType(t, &feegrant.AllowedMsgAllowance{}, grant)
	restricted := grant.(*feegrant.AllowedMsgAllowance)
	require.Equal(t, []string{"/cosmwasm.wasm.v1.MsgExecuteContract"}, restricted.AllowedMessages)
	allowed, err := restricted.GetAllowance()
	require.NoError(t, err)
	require.IsType(t, &feegrant.BasicAllowance{}, allowed)
	basic := allowed.(*feegrant.BasicAllowance)
	require.Nil(t, basic.Expiration)
	limit := "[]"
	if cap == memberAllowance {
		require.Empty(t, basic.SpendLimit)
	} else {
		require.True(t, coins(cap).Equal(basic.SpendLimit))
		limit = fmt.Sprintf(`[{"denom":"aipi","amount":"%d"}]`, cap)
	}

	// Match the exact granter/grantee query consumed by Wallet, including
	// the distinction between an empty spend_limit and a missing field.
	reply, err := ch.FeeGrantKeeper.Allowance(ch.ctx(), &feegrant.QueryAllowanceRequest{
		Granter: vault.String(), Grantee: card.String(),
	})
	require.NoError(t, err)
	body, err := ch.AppCodec().MarshalJSON(reply)
	require.NoError(t, err)
	require.JSONEq(t, fmt.Sprintf(`{"allowance":{"granter":%q,"grantee":%q,"allowance":{
		"@type":"/cosmos.feegrant.v1beta1.AllowedMsgAllowance",
		"allowed_messages":["/cosmwasm.wasm.v1.MsgExecuteContract"],
		"allowance":{"@type":"/cosmos.feegrant.v1beta1.BasicAllowance","spend_limit":%s,"expiration":null}
	}}}`, vault.String(), card.String(), limit), string(body))
}

const (
	noAllowance     = -1
	memberAllowance = 0 // An empty BasicAllowance spend limit.
	inviteAllowance = 2 * executeFee
	executeGas      = 800_000
)

func (ch *chain) status(vault, card sdk.AccAddress, members int, member, invited bool) {
	t := ch.t
	t.Helper()
	query := func(msg, want string) {
		t.Helper()
		raw, err := ch.WasmKeeper.QuerySmart(ch.ctx(), vault, []byte(msg))
		require.NoError(t, err)
		require.JSONEq(t, want, string(raw))
	}
	query(`{"config":{}}`, fmt.Sprintf(`{"denom":"aipi","member_count":%d}`, members))
	for field, exists := range map[string]bool{"member": member, "invitation": invited} {
		addr := fmt.Sprintf(`{"address":%q}`, card.String())
		response := "null"
		if exists {
			response = addr
		}
		query(fmt.Sprintf(`{%q:%s}`, field, addr), fmt.Sprintf(`{%q:%s}`, field, response))
	}
}

func execute(sender, vault sdk.AccAddress, msg string) sdk.Msg {
	return &wasm.MsgExecuteContract{Sender: sender.String(), Contract: vault.String(), Msg: []byte(msg)}
}

// Each successful message is sponsored. Verify debits independently of the
// feegrant keeper, including the 1 aipi account seed on every invitation.
func (ch *chain) sponsored(c controller, vault sdk.AccAddress, msg string, outflow int64) {
	t := ch.t
	t.Helper()
	vaultBefore, cardBefore := ch.balance(vault), ch.balance(c.address)
	ch.success(ch.sign(c, vault, executeGas, executeFee, execute(c.address, vault, msg)))
	require.Equal(t, vaultBefore-executeFee-outflow, ch.balance(vault))
	require.Equal(t, cardBefore, ch.balance(c.address))
	require.EqualValues(t, executeFee, ch.balance(auth.NewModuleAddress(auth.FeeCollectorName)))
}

// Ante rejection must neither charge fees nor consume the signer's sequence.
func (ch *chain) denied(c controller, vault sdk.AccAddress, msg sdk.Msg, expected *errorsmod.Error) {
	t := ch.t
	t.Helper()
	vaultBefore, cardBefore := ch.balance(vault), ch.balance(c.address)
	seq := ch.AccountKeeper.GetAccount(ch.ctx(), c.address).GetSequence()
	result := ch.block(ch.sign(c, vault, executeGas, executeFee, msg))[0]
	require.Equal(t, expected.Codespace(), result.Codespace, result.Log)
	require.Equal(t, expected.ABCICode(), result.Code, result.Log)
	require.Equal(t, vaultBefore, ch.balance(vault))
	require.Equal(t, cardBefore, ch.balance(c.address))
	require.Equal(t, seq, ch.AccountKeeper.GetAccount(ch.ctx(), c.address).GetSequence())
}

func TestVaultFeeGrant(t *testing.T) {
	config.SetBech32Prefixes(sdk.GetConfig())
	first, second := newController(t), newController(t)
	ch := newChain(t, first)
	vault := ch.createVault(first)
	require.EqualValues(t, initialBalance-deposit-storeFee-createFee, ch.balance(first.address))
	require.EqualValues(t, deposit, ch.balance(vault))
	require.Nil(t, ch.AccountKeeper.GetAccount(ch.ctx(), second.address))
	ch.status(vault, first.address, 1, true, false)
	ch.allowance(vault, first.address, memberAllowance)
	ch.allowance(vault, second.address, noAllowance)

	invite := fmt.Sprintf(`{"invite_card":{"address":%q}}`, second.address.String())
	cancel := fmt.Sprintf(`{"cancel_invitation":{"address":%q}}`, second.address.String())
	const accept = `{"accept_invitation":{}}`
	ch.sponsored(first, vault, invite, 1)
	require.EqualValues(t, 1, ch.balance(second.address))
	ch.status(vault, second.address, 1, false, true)
	ch.allowance(vault, second.address, inviteAllowance)
	ch.sponsored(first, vault, cancel, 0)
	ch.status(vault, second.address, 1, false, false)
	ch.allowance(vault, second.address, noAllowance)
	ch.denied(second, vault, execute(second.address, vault, accept), sdkerrors.ErrNotFound)
	require.EqualValues(t, 1, ch.balance(second.address))
	t.Log("cancellation retained the seed and revoked sponsorship")

	ch.sponsored(first, vault, invite, 1)
	require.EqualValues(t, 2, ch.balance(second.address))
	ch.status(vault, second.address, 1, false, true)
	ch.allowance(vault, second.address, inviteAllowance)
	ch.denied(second, vault, &bank.MsgSend{
		FromAddress: second.address.String(), ToAddress: first.address.String(), Amount: coins(1),
	}, feegrant.ErrMessageNotAllowed)
	ch.allowance(vault, second.address, inviteAllowance)
	ch.sponsored(second, vault, accept, 0)
	ch.status(vault, second.address, 2, true, false)
	ch.allowance(vault, second.address, memberAllowance)
	require.EqualValues(t, 2, ch.balance(second.address))
	t.Log("vault funded acceptance and replaced the bounded invitation allowance")

	const amount = 42_000
	recipient := sdk.AccAddress(bytes.Repeat([]byte{7}, 20))
	payment := fmt.Sprintf(`{"transfer":{"recipient":%q,"amount":"%d"}}`, recipient.String(), amount)
	ch.sponsored(second, vault, payment, amount)
	require.EqualValues(t, amount, ch.balance(recipient))
	remove := fmt.Sprintf(`{"remove_card":{"address":%q}}`, first.address.String())
	ch.sponsored(second, vault, remove, 0)
	ch.status(vault, first.address, 1, false, false)
	ch.allowance(vault, first.address, noAllowance)
	ch.status(vault, second.address, 1, true, false)
	ch.allowance(vault, second.address, memberAllowance)
	ch.denied(first, vault, execute(first.address, vault, payment), sdkerrors.ErrNotFound)

	// Direct payment of fees by the removed card passes ante checks but cannot
	// restore membership. Only the former controller pays for this failure.
	vaultBefore, cardBefore := ch.balance(vault), ch.balance(first.address)
	failed := ch.block(ch.sign(first, nil, executeGas, executeFee, execute(first.address, vault, payment)))[0]
	require.Equal(t, wasm.ErrExecuteFailed.ABCICode(), failed.Code, failed.Log)
	require.Equal(t, wasm.ErrExecuteFailed.Codespace(), failed.Codespace, failed.Log)
	require.Contains(t, failed.Log, "only an active card")
	require.Equal(t, cardBefore-executeFee, ch.balance(first.address))
	require.Equal(t, vaultBefore, ch.balance(vault))
	require.EqualValues(t, amount, ch.balance(recipient))
	t.Log("removal revoked both sponsorship and vault spending authority")

	// A failed execution can leave exactly one fee in an invitation grant.
	oneFeeLeft := func(card controller) {
		t.Helper()
		ch.sponsored(second, vault, fmt.Sprintf(`{"invite_card":{"address":%q}}`, card.address.String()), 1)
		ch.allowance(vault, card.address, inviteAllowance)
		rejected := ch.block(ch.sign(card, vault, executeGas, executeFee, execute(card.address, vault, payment)))[0]
		require.NotZero(t, rejected.Code)
		require.Contains(t, rejected.Log, "only an active card")
		ch.allowance(vault, card.address, executeFee)
	}

	// Wallet's controller-paid fallback leaves the grant for the contract to replace.
	oneFeeLeft(first)
	vaultBefore, cardBefore = ch.balance(vault), ch.balance(first.address)
	ch.success(ch.sign(first, nil, executeGas, executeFee, execute(first.address, vault, accept)))
	require.Equal(t, vaultBefore, ch.balance(vault))
	require.Equal(t, cardBefore-executeFee, ch.balance(first.address))
	ch.allowance(vault, first.address, memberAllowance)
	ch.status(vault, first.address, 2, true, false)

	// A sponsored retry instead exhausts the grant. Ante deletes it before
	// accept_invitation can revoke it, charging the fee but leaving the invitation.
	third := newController(t)
	oneFeeLeft(third)
	vaultBefore = ch.balance(vault)
	failed = ch.block(ch.sign(third, vault, executeGas, executeFee, execute(third.address, vault, accept)))[0]
	require.NotZero(t, failed.Code, failed.Log)
	require.Contains(t, failed.Log, "fee-grant not found")
	require.Equal(t, vaultBefore-executeFee, ch.balance(vault))
	ch.allowance(vault, third.address, noAllowance)
	ch.status(vault, third.address, 2, false, true)
	t.Log("only controller-paid acceptance succeeded with exactly one sponsored fee remaining")

	// Once the grant has gone, both paths that revoke it fail. Funding
	// the invited controller does not repair the missing grant.
	fund := fmt.Sprintf(`{"transfer":{"recipient":%q,"amount":"%d"}}`, third.address.String(), executeFee)
	ch.sponsored(second, vault, fund, executeFee)
	vaultBefore, cardBefore = ch.balance(vault), ch.balance(third.address)
	failed = ch.block(ch.sign(third, nil, executeGas, executeFee, execute(third.address, vault, accept)))[0]
	require.NotZero(t, failed.Code, failed.Log)
	require.Contains(t, failed.Log, "fee-grant not found")
	require.Equal(t, cardBefore-executeFee, ch.balance(third.address))
	require.Equal(t, vaultBefore, ch.balance(vault))
	ch.status(vault, third.address, 2, false, true)
	cancel = fmt.Sprintf(`{"cancel_invitation":{"address":%q}}`, third.address.String())
	failed = ch.block(ch.sign(second, vault, executeGas, executeFee, execute(second.address, vault, cancel)))[0]
	require.NotZero(t, failed.Code, failed.Log)
	require.Contains(t, failed.Log, "fee-grant not found")
	require.Equal(t, vaultBefore-executeFee, ch.balance(vault))
	ch.allowance(vault, third.address, noAllowance)
	ch.status(vault, third.address, 2, false, true)
	t.Log("without the invitation grant both self-paid acceptance and cancellation failed after charging fees")
}
